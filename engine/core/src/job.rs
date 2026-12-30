//! Progress, pausing, cancellation and questions for long-running work.

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const EMIT_EVERY: Duration = Duration::from_millis(80);

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Progress {
    pub phase: String,
    pub items_total: u64,
    pub items_done: u64,
    pub bytes_total: u64,
    pub bytes_done: u64,
    pub current: String,
    pub bytes_per_sec: u64,
    pub eta_secs: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Question {
    /// `conflict` or `error`.
    pub kind: &'static str,
    pub source: String,
    pub target: String,
    pub source_size: u64,
    pub target_size: u64,
    pub source_mtime: i64,
    pub target_mtime: i64,
    pub message: String,
    /// False when source and target differ in type, so replacing would destroy a tree.
    pub can_replace: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Replace,
    ReplaceOlder,
    KeepBoth,
    Skip,
    Retry,
    Cancel,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Answer {
    pub action: Action,
    #[serde(default)]
    pub all: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "event", content = "data", rename_all = "snake_case")]
pub enum Event {
    Progress(Progress),
    Ask(Question),
    /// Partial results, for example a batch of search hits.
    Items(serde_json::Value),
}

type Sink = dyn Fn(Event) + Send + Sync;

#[derive(Default)]
struct State {
    paused: bool,
    cancelled: bool,
    answer: Option<Answer>,
}

struct Meter {
    p: Progress,
    last_emit: Instant,
    mark: Instant,
    mark_bytes: u64,
    rate: f64,
}

pub struct JobCtl {
    state: Mutex<State>,
    wake: Condvar,
    meter: Mutex<Meter>,
    sink: Arc<Sink>,
    interactive: bool,
    /// Not for the history, such as filling a temporary folder.
    pub(crate) unrecorded: bool,
    pub(crate) journal: Mutex<Option<crate::history::Journal>>,
    /// The history has this work already.
    pub(crate) recorded: AtomicBool,
    /// Work that ended well for Bifold, but not for the program that it ran.
    pub(crate) failed: Mutex<Option<String>>,
}

impl JobCtl {
    pub fn new(sink: impl Fn(Event) + Send + Sync + 'static) -> Self {
        let now = Instant::now();
        Self {
            state: Mutex::default(),
            wake: Condvar::new(),
            meter: Mutex::new(Meter { p: Progress::default(), last_emit: now, mark: now, mark_bytes: 0, rate: 0.0 }),
            sink: Arc::new(sink),
            interactive: true,
            unrecorded: false,
            journal: Mutex::new(None),
            recorded: AtomicBool::new(false),
            failed: Mutex::new(None),
        }
    }
    /// A controller nobody listens to; every question is answered with "skip".
    pub fn silent() -> Self {
        Self { interactive: false, ..Self::new(|_| {}) }
    }

    pub(crate) fn unrecorded(mut self) -> Self {
        self.unrecorded = true;
        self
    }

    pub fn pause(&self) {
        self.state.lock().unwrap().paused = true;
    }
    pub fn resume(&self) {
        self.state.lock().unwrap().paused = false;
        self.wake.notify_all();
    }
    pub fn cancel(&self) {
        self.state.lock().unwrap().cancelled = true;
        self.wake.notify_all();
    }
    pub fn answer(&self, a: Answer) {
        self.state.lock().unwrap().answer = Some(a);
        self.wake.notify_all();
    }

    /// Call often: blocks while paused and fails once cancelled.
    pub fn checkpoint(&self) -> Result<()> {
        let mut s = self.state.lock().unwrap();
        let mut waited = false;
        while s.paused && !s.cancelled {
            waited = true;
            s = self.wake.wait(s).unwrap();
        }
        if s.cancelled {
            return Err(Error::cancelled());
        }
        drop(s);
        if waited {
            self.restart_clock();
        }
        Ok(())
    }

    pub fn ask(&self, q: Question) -> Result<Answer> {
        if !self.interactive {
            return Ok(Answer { action: Action::Skip, all: false });
        }
        self.state.lock().unwrap().answer = None;
        self.flush();
        (self.sink)(Event::Ask(q));
        let mut s = self.state.lock().unwrap();
        loop {
            if s.cancelled {
                return Err(Error::cancelled());
            }
            if let Some(a) = s.answer.take() {
                drop(s);
                self.restart_clock();
                return if a.action == Action::Cancel { Err(Error::cancelled()) } else { Ok(a) };
            }
            s = self.wake.wait(s).unwrap();
        }
    }

    /// Paused, cancelled: to pass on to whoever does the work.
    #[cfg(unix)]
    pub(crate) fn wishes(&self) -> (bool, bool) {
        let s = self.state.lock().unwrap();
        (s.paused, s.cancelled)
    }
    /// Show the progress of whoever does the work.
    #[cfg(unix)]
    pub(crate) fn relay(&self, p: Progress) {
        self.meter.lock().unwrap().p = p.clone();
        (self.sink)(Event::Progress(p));
    }

    pub fn items(&self, v: serde_json::Value) {
        (self.sink)(Event::Items(v));
    }

    fn restart_clock(&self) {
        let mut m = self.meter.lock().unwrap();
        m.mark = Instant::now();
        m.mark_bytes = m.p.bytes_done;
    }

    pub fn phase(&self, name: &str) {
        self.meter.lock().unwrap().p.phase = crate::i18n::tr(name).into();
        self.flush();
    }
    pub fn totals(&self, items: u64, bytes: u64) {
        let mut m = self.meter.lock().unwrap();
        m.p.items_total = items;
        m.p.bytes_total = bytes;
    }
    pub fn add_totals(&self, items: u64, bytes: u64) {
        let mut m = self.meter.lock().unwrap();
        m.p.items_total += items;
        m.p.bytes_total += bytes;
    }
    pub fn current(&self, name: &str) {
        self.meter.lock().unwrap().p.current = name.into();
        self.tick(0, 0);
    }
    /// Undo byte progress for a file that has to be started again.
    pub fn rewind(&self, bytes: u64) {
        let mut m = self.meter.lock().unwrap();
        m.p.bytes_done = m.p.bytes_done.saturating_sub(bytes);
        m.mark_bytes = m.mark_bytes.min(m.p.bytes_done);
    }
    pub fn tick(&self, items: u64, bytes: u64) {
        let mut m = self.meter.lock().unwrap();
        m.p.items_done += items;
        m.p.bytes_done += bytes;
        let now = Instant::now();
        let dt = now.duration_since(m.mark).as_secs_f64();
        if dt >= 0.4 {
            let inst = (m.p.bytes_done - m.mark_bytes) as f64 / dt;
            m.rate = if m.rate == 0.0 { inst } else { m.rate * 0.7 + inst * 0.3 };
            m.mark = now;
            m.mark_bytes = m.p.bytes_done;
            m.p.bytes_per_sec = m.rate as u64;
            let left = m.p.bytes_total.saturating_sub(m.p.bytes_done) as f64;
            m.p.eta_secs = (m.rate > 1.0 && m.p.bytes_total > 0).then(|| (left / m.rate).ceil() as u64);
        }
        if now.duration_since(m.last_emit) >= EMIT_EVERY {
            m.last_emit = now;
            let p = m.p.clone();
            drop(m);
            (self.sink)(Event::Progress(p));
        }
    }
    pub fn flush(&self) {
        let p = {
            let mut m = self.meter.lock().unwrap();
            m.last_emit = Instant::now();
            m.p.clone()
        };
        (self.sink)(Event::Progress(p));
    }
}
