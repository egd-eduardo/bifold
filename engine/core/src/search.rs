//! Recursive search by name, attributes and content. No index: it walks the
//! tree on all cores and checks the cheapest conditions first.

use crate::archive::{self, Format};
use crate::criteria::{Criteria, Subject};
use crate::error::Result;
use crate::job::JobCtl;
use crate::listing::{self, DIR, HIDDEN, READ_ONLY, SYMLINK};
use ignore::{WalkBuilder, WalkState};
use regex::bytes::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const WINDOW: usize = 1 << 20;
/// Longest match guaranteed to be found across a window border.
const OVERLAP: usize = 1 << 14;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Query {
    pub roots: Vec<PathBuf>,
    pub criteria: Criteria,
    pub text: String,
    pub text_regex: bool,
    pub text_case_sensitive: bool,
    pub include_hidden: bool,
    pub in_archives: bool,
    pub max_depth: Option<usize>,
    /// 0 means no limit.
    pub max_results: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hit {
    pub path: String,
    /// Set for a hit inside the archive at `path`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inner: Option<String>,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
}
#[derive(Debug, Clone, Default, Serialize)]
pub struct Summary {
    pub hits: u64,
    pub scanned: u64,
    pub unreadable: u64,
    pub truncated: bool,
}

struct Text {
    bytes: Regex,
    wide: Option<regex::Regex>,
}
impl Text {
    fn new(q: &Query) -> Result<Option<Self>> {
        if q.text.is_empty() {
            return Ok(None);
        }
        let p = if q.text_regex { q.text.clone() } else { regex::escape(&q.text) };
        let bytes = RegexBuilder::new(&p).case_insensitive(!q.text_case_sensitive).multi_line(true).build()?;
        let wide = regex::RegexBuilder::new(&p).case_insensitive(!q.text_case_sensitive).multi_line(true).build().ok();
        Ok(Some(Self { bytes, wide }))
    }
    /// Line number and text of the first match.
    fn find(&self, ctl: &JobCtl, path: &Path) -> Result<Option<(u64, String)>> {
        let mut f = File::open(path)?;
        let mut head = [0u8; 2];
        let n = f.read(&mut head)?;
        f.seek(SeekFrom::Start(0))?;
        if n == 2 && matches!(head, [0xff, 0xfe] | [0xfe, 0xff]) {
            let mut raw = vec![];
            f.take(64 << 20).read_to_end(&mut raw)?;
            let enc = if head[0] == 0xff { encoding_rs::UTF_16LE } else { encoding_rs::UTF_16BE };
            let s = enc.decode(&raw).0;
            return Ok(self.wide.as_ref().and_then(|r| r.find(&s)).map(|m| line_at(s.as_bytes(), m.start(), 1)));
        }
        let mut buf = vec![0u8; WINDOW + OVERLAP];
        let (mut have, mut line) = (0, 1u64);
        loop {
            ctl.checkpoint()?;
            let n = crate::ops::read_full(&mut f, &mut buf[have..])?;
            let len = have + n;
            let last = len < buf.len();
            if let Some(m) = self.bytes.find(&buf[..len]) {
                return Ok(Some(line_at(&buf[..len], m.start(), line)));
            }
            if last {
                return Ok(None);
            }
            let keep = len - OVERLAP;
            line += buf[..keep].iter().filter(|b| **b == b'\n').count() as u64;
            buf.copy_within(keep..len, 0);
            have = OVERLAP;
        }
    }
}
fn line_at(buf: &[u8], at: usize, first: u64) -> (u64, String) {
    let line = first + buf[..at].iter().filter(|b| **b == b'\n').count() as u64;
    let start = buf[..at].iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1).max(at.saturating_sub(80));
    let end = buf[at..].iter().position(|b| *b == b'\n').map_or(buf.len(), |i| at + i).min(start + 240);
    let s: String = String::from_utf8_lossy(&buf[start..end]).chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    (line, s.trim().into())
}

struct Batch {
    hits: Vec<Hit>,
    sent: Instant,
}

/// Hits are delivered in batches through [`JobCtl::items`].
pub fn search(ctl: &JobCtl, q: &Query) -> Result<Summary> {
    let matcher = q.criteria.matcher()?;
    let text = Text::new(q)?;
    let Some((first, rest)) = q.roots.split_first() else { return Ok(Summary::default()) };
    let mut b = WalkBuilder::new(first);
    rest.iter().for_each(|r| _ = b.add(r));
    b.standard_filters(false).follow_links(false).max_depth(q.max_depth).threads(std::thread::available_parallelism().map_or(4, |n| n.get()).min(8));
    ctl.phase("Searching");

    let (hits, scanned, unreadable) = (AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0));
    let batch = Mutex::new(Batch { hits: vec![], sent: Instant::now() });
    let max = if q.max_results == 0 { u64::MAX } else { q.max_results };
    let emit = |h: Hit| {
        if hits.fetch_add(1, Ordering::Relaxed) >= max {
            return false;
        }
        let mut b = batch.lock().unwrap();
        b.hits.push(h);
        if b.hits.len() >= 500 || b.sent.elapsed() > Duration::from_millis(100) {
            b.sent = Instant::now();
            let out = std::mem::take(&mut b.hits);
            drop(b);
            ctl.items(serde_json::to_value(out).unwrap_or_default());
        }
        true
    };

    b.build_parallel().run(|| {
        Box::new(|entry| {
            if ctl.checkpoint().is_err() {
                return WalkState::Quit;
            }
            let Ok(e) = entry else {
                unreadable.fetch_add(1, Ordering::Relaxed);
                return WalkState::Continue;
            };
            if e.depth() == 0 {
                return WalkState::Continue;
            }
            scanned.fetch_add(1, Ordering::Relaxed);
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(meta) = e.metadata() else {
                unreadable.fetch_add(1, Ordering::Relaxed);
                return WalkState::Continue;
            };
            let info = listing::entry_from(name, &meta, || None);
            if info.is(HIDDEN) && !q.include_hidden {
                return if info.is(DIR) { WalkState::Skip } else { WalkState::Continue };
            }
            ctl.tick(1, 0);
            if meta.is_dir() {
                ctl.current(&e.path().to_string_lossy());
            }
            let path = || e.path().to_string_lossy().into_owned();
            if matcher.matches(&info.subject()) {
                let found = match &text {
                    None => Some(None),
                    Some(t) if meta.is_file() => match t.find(ctl, e.path()) {
                        Ok(m) => m.map(Some),
                        Err(e) if e.is_cancelled() => return WalkState::Quit,
                        Err(_) => {
                            unreadable.fetch_add(1, Ordering::Relaxed);
                            None
                        }
                    },
                    Some(_) => None,
                };
                if let Some(m) = found {
                    let (line, snippet) = m.map_or((None, None), |(l, s)| (Some(l), Some(s)));
                    if !emit(Hit { path: path(), inner: None, is_dir: info.is(DIR), size: info.size, mtime: info.mtime, line, snippet }) {
                        return WalkState::Quit;
                    }
                }
            }
            if q.in_archives && text.is_none() && meta.is_file() && Format::from_name(e.path()).is_some() {
                let Ok(items) = archive::entries(e.path(), None) else {
                    unreadable.fetch_add(1, Ordering::Relaxed);
                    return WalkState::Continue;
                };
                for i in items.iter() {
                    let is_dir = i.what == archive::What::Dir;
                    let s = Subject {
                        name: i.name.trim_end_matches('/').rsplit('/').next().unwrap_or(""),
                        is_dir,
                        size: i.size,
                        mtime: i.mtime,
                        hidden: false,
                        read_only: i.mode.is_some_and(|m| m & 0o222 == 0) && info.is(READ_ONLY),
                        symlink: i.what == archive::What::Symlink || info.is(SYMLINK),
                    };
                    if matcher.matches(&s)
                        && !emit(Hit { path: path(), inner: Some(i.name.clone()), is_dir, size: i.size, mtime: i.mtime, line: None, snippet: None })
                    {
                        return WalkState::Quit;
                    }
                }
            }
            WalkState::Continue
        })
    });
    let rest = std::mem::take(&mut batch.lock().unwrap().hits);
    if !rest.is_empty() {
        ctl.items(serde_json::to_value(rest).unwrap_or_default());
    }
    ctl.checkpoint()?;
    let n = hits.into_inner();
    Ok(Summary { hits: n.min(max), scanned: scanned.into_inner(), unreadable: unreadable.into_inner(), truncated: n > max })
}
