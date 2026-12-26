//! What the preview pane shows, the same on Windows and Linux: which file is
//! under the cursor, and what can be said about it without changing or
//! downloading it.

use crate::format::{bytes, date};
use crate::panel::{Panel, child, display};
use bifold_core::i18n::tr;
use bifold_core::listing::{DIR, DISGUISED, SIZE_KNOWN};
use bifold_core::{disguise, platform, remote, view};
use std::path::{Path, PathBuf};

const TEXT: usize = 128 * 1024;
/// These are shown as pictures, although some of them can be read as text.
const PICTURES: [&str; 18] = ["png", "jpg", "jpeg", "gif", "bmp", "ico", "tif", "tiff", "webp", "svg", "heic", "heif", "avif", "pdf", "mp4", "mov", "mkv", "avi"];

/// The item under the cursor.
#[derive(Clone, Default, PartialEq)]
pub struct Subject {
    pub path: String,
    /// `None` for what is not simply a file on a disk
    pub file: Option<PathBuf>,
    pub name: String,
    /// The name is misleading.
    pub odd: bool,
    pub size: Option<u64>,
    pub time: i64,
}
impl Subject {
    pub fn of(p: &Panel) -> Subject {
        let Some(e) = p.row() else { return Subject::default() };
        // Not where the panel is going, but where this row comes from
        let Some(at) = p.listing.borrow().as_ref().map(|l| child(&l.location, &e.name)) else { return Subject::default() };
        let odd = e.is(DISGUISED);
        Subject {
            path: display(&at), file: (at.inner.is_none() && !remote::is_remote(&at.path)).then_some(at.path),
            name: if odd { disguise::shown(&e.name) } else { e.name.clone() }, odd,
            size: (!e.is(DIR) || e.is(SIZE_KNOWN)).then_some(e.size), time: e.mtime,
        }
    }
    pub fn info(&self, part: bool) -> String {
        if self.path.is_empty() {
            return String::new();
        }
        let part = part.then(|| tr("only the beginning is shown").to_string());
        [self.size.map(bytes), part, Some(date(self.time))].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
    }
    /// What can be said without reading the file.
    pub fn note(&self) -> Option<&'static str> {
        if self.path.is_empty() {
            Some(tr("Select a file to see it here."))
        } else if self.file.is_none() {
            Some(tr(if self.size.is_none() { "There is nothing to show for this item." } else { "Files in archives and on servers are not fetched for the preview. Use View to look at this one." }))
        } else {
            None
        }
    }
}
pub enum Content<P> {
    Picture(P),
    /// The text, and whether there is more of it
    Text(String, bool),
    Note(String),
}
/// Text as the controls can show it: plain line ends, no zeros, and no endless
/// lines, which some programs write and which take GTK many seconds to lay out.
pub fn drawable(s: &str) -> String {
    const LINE: usize = 1000;
    let mut out = String::with_capacity(s.len() + s.len() / LINE + 1);
    let mut n = 0;
    let mut c = s.chars().peekable();
    while let Some(x) = c.next() {
        let x = match x {
            '\r' if c.peek() == Some(&'\n') => continue,
            '\r' => '\n',
            '\0' => '\u{2400}',
            x => x,
        };
        n = if x == '\n' { 0 } else { n + 1 };
        if n > LINE {
            out.push('\n');
            n = 1;
        }
        out.push(x);
    }
    out
}
/// Read a file for the pane. This can take a while: not for the thread of the
/// windows. `picture` makes a picture if the system can.
pub fn read<P>(p: &Path, picture: impl Fn(&Path) -> Option<P>) -> Content<P> {
    let m = match std::fs::metadata(p) {
        Ok(m) => m,
        Err(e) => return Content::Note(e.to_string()),
    };
    // Reading a pipe or a device could wait for ever.
    if !m.is_file() {
        return Content::Note(tr("There is nothing to show for this item.").into());
    }
    if platform::is_elsewhere(&m) {
        return Content::Note(tr("This file is not on this computer yet. Opening it downloads it.").into());
    }
    let kind = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let looks = PICTURES.contains(&&*kind);
    if looks && let Some(x) = picture(p) {
        return Content::Picture(x);
    }
    match view::probe(p) {
        Err(e) => return Content::Note(e.to_string()),
        // The inside of a PDF is of no use to anybody.
        Ok(x) if !x.binary && kind != "pdf" => return match view::text(p, 0, TEXT, None) {
            Ok(t) => Content::Text(drawable(&t.text), t.next < t.size),
            Err(e) => Content::Note(e.to_string()),
        },
        Ok(_) => {}
    }
    if !looks && let Some(x) = picture(p) {
        return Content::Picture(x);
    }
    Content::Note(tr("There is nothing to show for this item.").into())
}
