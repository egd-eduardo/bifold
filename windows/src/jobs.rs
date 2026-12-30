//! Work in the background, with progress, pause, cancel and questions.

use bifold_core::history;
use bifold_core::i18n::tr;
use bifold_core::t;
use crate::app::app;
use crate::form;
use crate::format::{bytes, count, date};
use crate::win::*;
use bifold_core::error::{Error, Kind, Result};
use bifold_core::job::{Action, Answer, Event, JobCtl, Progress, Question};
use bifold_core::ops::Report;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::null_mut;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};

const NEWS: u32 = WM_APP + 1;
type Outcome = Result<Box<dyn Any + Send>>;
enum News {
    Event(Event),
    Done(Outcome),
}
struct Running {
    title: String,
    outlives: bool,
    ctl: Arc<JobCtl>,
    window: HWND,
    items: Option<Rc<dyn Fn(serde_json::Value)>>,
    progress: Option<Rc<dyn Fn(&Progress)>>,
    done: Box<dyn FnOnce(Outcome)>,
}
thread_local! {
    static JOBS: RefCell<HashMap<u64, Running>> = RefCell::default();
}
/// The window that receives news from the workers.
static POST: AtomicIsize = AtomicIsize::new(0);
struct Mailbox;
impl Handler for Mailbox {
    fn message(&self, _: HWND, m: u32, w: usize, l: isize) -> Option<isize> {
        if m != NEWS {
            return None;
        }
        // SAFETY: made by `tell_ui`, and each message is received once.
        let n = unsafe { Box::from_raw(l as *mut News) };
        receive(w as u64, *n);
        Some(0)
    }
}
pub fn start() {
    let h = open(Rc::new(Mailbox), "", WS_POPUP, 0, null_mut(), (0, 0));
    POST.store(h as isize, Ordering::Release);
}
fn tell_ui(id: u64, n: News) {
    let p = Box::into_raw(Box::new(n));
    unsafe {
        if PostMessageW(POST.load(Ordering::Acquire) as HWND, NEWS, id as usize, p as isize) == 0 {
            drop(Box::from_raw(p));
        }
    }
}

/// How a job shows itself.
#[derive(Default)]
pub struct Show {
    /// Window for questions. A progress window opens too, unless `quiet`.
    pub owner: HWND2,
    pub quiet: bool,
    /// It goes on when Bifold closes, so nobody waits for it.
    pub outlives: bool,
    pub items: Option<Rc<dyn Fn(serde_json::Value)>>,
    pub progress: Option<Rc<dyn Fn(&Progress)>>,
}
impl Show {
    pub fn over(owner: HWND) -> Show {
        Show { owner: HWND2(owner), ..Show::default() }
    }
    pub fn quietly(owner: HWND) -> Show {
        Show { quiet: true, ..Show::over(owner) }
    }
}
#[derive(Clone, Copy)]
pub struct HWND2(pub HWND);
impl Default for HWND2 {
    fn default() -> Self {
        HWND2(null_mut())
    }
}

pub fn run<T: Any + Send>(title: &str, how: Show, work: impl FnOnce(&JobCtl) -> Result<T> + Send + 'static, done: impl FnOnce(Result<T>) + 'static) -> Arc<JobCtl> {
    let title = tr(title);
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let ctl = Arc::new(JobCtl::new(move |e| tell_ui(id, News::Event(e))));
    let window = if how.quiet { how.owner.0 } else { ProgressWindow::open(title, ctl.clone(), how.owner.0) };
    let done = Box::new(move |r: Outcome| done(r.map(|b| *b.downcast::<T>().expect("a job gives what it promised"))));
    JOBS.with_borrow_mut(|j| j.insert(id, Running { title: title.into(), outlives: how.outlives, ctl: ctl.clone(), window, items: how.items, progress: how.progress, done }));
    if !how.quiet {
        WINDOWS.with_borrow_mut(|w| w.insert(window as isize, id));
    }
    let c = ctl.clone();
    std::thread::spawn(move || {
        let r = catch_unwind(AssertUnwindSafe(|| work(&c))).unwrap_or_else(|_| Err(Error::new(Kind::Io, "Internal error")));
        tell_ui(id, News::Done(r.map(|v| Box::new(v) as Box<dyn Any + Send>)));
    });
    ctl
}
/// Work that has a window of its own is running.
pub fn busy() -> bool {
    JOBS.with_borrow(|j| WINDOWS.with_borrow(|w| w.values().any(|id| j.get(id).is_some_and(|r| !r.outlives))))
}
pub fn anything() -> bool {
    JOBS.with_borrow(|j| !j.is_empty())
}
pub fn cancel_all() {
    JOBS.with_borrow(|j| j.values().filter(|r| !r.outlives).for_each(|r| r.ctl.cancel()));
}

fn receive(id: u64, n: News) {
    match n {
        News::Event(Event::Progress(p)) => {
            let Some((w, f)) = JOBS.with_borrow(|j| j.get(&id).map(|r| (r.window, r.progress.clone()))) else { return };
            f.inspect(|f| f(&p));
            ProgressWindow::update(w, &p);
        }
        News::Event(Event::Items(v)) => {
            JOBS.with_borrow(|j| j.get(&id).and_then(|r| r.items.clone())).inspect(|f| f(v));
        }
        News::Event(Event::Ask(q)) => {
            let Some((w, ctl)) = JOBS.with_borrow(|j| j.get(&id).map(|r| (r.window, r.ctl.clone()))) else { return };
            // A hidden window cannot take the keyboard back after the question.
            unsafe {
                if PARTS.with_borrow(|p| p.contains_key(&(w as isize))) && IsWindowVisible(w) == 0 {
                    KillTimer(w, SHOW);
                    ShowWindow(w, SW_SHOWNOACTIVATE);
                }
            }
            ctl.answer(question(w, &q));
        }
        News::Done(r) => {
            let Some(j) = JOBS.with_borrow_mut(|j| j.remove(&id)) else { return };
            let shown = WINDOWS.with_borrow_mut(|w| w.remove(&(j.window as isize))).is_some();
            if shown || j.outlives {
                history::finish(&j.ctl, &j.title, r.as_ref().err(), r.as_ref().ok().and_then(|v| v.downcast_ref()));
            }
            if shown {
                // Its owner first, or Windows activates another program.
                unsafe {
                    let o = GetWindow(j.window, GW_OWNER);
                    // Nothing active, or this window: the keyboard goes back to the owner.
                    let active = GetActiveWindow();
                    if !o.is_null() && (active == j.window || active.is_null()) {
                        SetActiveWindow(o);
                        if GetForegroundWindow() == j.window {
                            SetForegroundWindow(o);
                        }
                    }
                    DestroyWindow(j.window);
                }
            }
            (j.done)(r);
        }
    }
}

fn question(owner: HWND, q: &Question) -> Answer {
    let name = q.target.rsplit(['\\', '/']).next().unwrap_or(&q.target);
    let all = |a: &form::Answer| a.on(0);
    let cancel = Answer { action: Action::Cancel, all: false };
    match q.kind {
        "conflict" => {
            let side = |s: u64, t: i64| t!("{}, changed {}", bytes(s), date(t));
            let what = t!("{}\n\nExisting:  {}\nNew:  {}{}", q.target, side(q.target_size, q.target_mtime), side(q.source_size, q.source_mtime),
                if q.source_mtime > q.target_mtime { t!("  (newer)") } else if q.source_mtime < q.target_mtime { t!("  (older)") } else { String::new() }
            );
            let acts: &[(&str, Action)] = if q.can_replace {
                &[("Keep Both", Action::KeepBoth), ("Replace", Action::Replace), ("Replace If Newer", Action::ReplaceOlder), ("Skip", Action::Skip)]
            } else {
                &[("Keep Both", Action::KeepBoth), ("Skip", Action::Skip)]
            };
            let names: Vec<_> = acts.iter().map(|a| a.0).chain(["Cancel"]).collect();
            form::ask(owner, &t!("“{}” already exists", name), &what, vec![form::check("Do this for all that follow", false)], &names)
                .map_or(cancel, |a| Answer { action: acts[a.button].1, all: all(&a) })
        }
        "space" => form::ask(owner, "There is not enough space", &q.message, vec![], &["Cancel", "Try Anyway"]).map_or(cancel, |_| Answer { action: Action::Retry, all: true }),
        _ => form::ask(owner, &t!("There is a problem with “{}”", name), &format!("{}\n\n{}", q.message, q.source), vec![form::check("Do this for all that follow", false)], &["Try Again", "Skip", "Cancel"])
            .map_or(cancel, |a| Answer { action: [Action::Retry, Action::Skip][a.button], all: all(&a) }),
    }
}

/// Say what did not work, once the work is over.
pub fn report(owner: HWND, title: &str, r: &Result<Report>) {
    match r {
        Err(e) if e.is_cancelled() => {}
        Err(e) => app().refused(owner, title, e),
        Ok(r) if !r.errors.is_empty() => {
            let mut t: Vec<_> = r.errors.iter().take(8).map(|e| e.to_string()).collect();
            if r.errors.len() > 8 {
                t.push(t!("… and {} more", r.errors.len() - 8));
            }
            if r.admin.is_empty() {
                form::tell(owner, title, &t.join("\r\n"));
            } else {
                app().restart_as_admin(owner, title, &format!("{}\n\n{}", t.join("\n"), tr(crate::app::AGAIN)), None);
            }
        }
        Ok(_) => {}
    }
}

// ---------------------------------------------------------------- progress

thread_local! { static WINDOWS: RefCell<HashMap<isize, u64>> = RefCell::default(); }
struct ProgressWindow {
    ctl: Arc<JobCtl>,
    paused: Cell<bool>,
    parts: Cell<[HWND; 5]>,
}
const SHOW: usize = 1;
impl ProgressWindow {
    fn open(title: &str, ctl: Arc<JobCtl>, owner: HWND) -> HWND {
        let x = Rc::new(ProgressWindow { ctl, paused: Cell::new(false), parts: Cell::new([null_mut(); 5]) });
        let h = open(x.clone(), title, WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX, WS_EX_CONTROLPARENT, owner, (460, 172));
        let p = |v| px(h, v);
        let wide = client(h).right - p(32);
        let name = create("STATIC", tr("Preparing…"), SS_NOPREFIX | SS_PATHELLIPSIS, 0, h, 0);
        let bar = create("msctls_progress32", "", PBS_SMOOTH, 0, h, 0);
        send(bar, PBM_SETRANGE32, 0, 1000);
        let note = create("STATIC", "", SS_NOPREFIX | SS_ENDELLIPSIS, 0, h, 0);
        let pause = create("BUTTON", tr("Pause"), WS_TABSTOP, 0, h, 10);
        let stop = create("BUTTON", tr("Cancel"), WS_TABSTOP, 0, h, IDCANCEL as usize);
        place(name, p(16), p(14), wide, p(18));
        place(bar, p(16), p(38), wide, p(16));
        place(note, p(16), p(62), wide, p(18));
        let y = client(h).bottom - p(41);
        place(stop, p(16) + wide - p(84), y, p(84), p(27));
        place(pause, p(16) + wide - p(176), y, p(84), p(27));
        x.parts.set([name, bar, note, pause, stop]);
        PARTS.with_borrow_mut(|w| w.insert(h as isize, x));
        // Short work never shows it.
        unsafe { SetTimer(h, SHOW, 400, None) };
        h
    }
    fn update(h: HWND, p: &Progress) {
        let Some(x) = PARTS.with_borrow(|w| w.get(&(h as isize)).cloned()) else { return };
        let [name, bar, note, ..] = x.parts.get();
        set_text(name, if p.current.is_empty() { &p.phase } else { &p.current });
        let share = if p.bytes_total > 0 { p.bytes_done as f64 / p.bytes_total as f64 } else if p.items_total > 0 { p.items_done as f64 / p.items_total as f64 } else { 0.0 };
        send(bar, PBM_SETPOS, (share.min(1.0) * 1000.0) as usize, 0);
        let mut t = vec![];
        if p.bytes_total > 0 {
            t.push(t!("{} of {}", bytes(p.bytes_done), bytes(p.bytes_total)));
        } else if p.items_done > 0 {
            t.push(count(p.items_done, "item"));
        }
        if p.bytes_per_sec > 0 {
            t.push(format!("{}/s", bytes(p.bytes_per_sec)));
        }
        if let Some(s) = p.eta_secs {
            t.push(if s < 60 { t!("{} s left", s) } else { t!("{} min left", s.div_ceil(60)) });
        }
        set_text(note, &t.join("  ·  "));
    }
}
thread_local! { static PARTS: RefCell<HashMap<isize, Rc<ProgressWindow>>> = RefCell::default(); }
impl Handler for ProgressWindow {
    fn message(&self, h: HWND, m: u32, w: usize, _: isize) -> Option<isize> {
        match m {
            WM_TIMER => unsafe {
                KillTimer(h, SHOW);
                ShowWindow(h, SW_SHOWNOACTIVATE);
            },
            WM_COMMAND if w & 0xffff == 10 => {
                self.paused.set(!self.paused.get());
                if self.paused.get() { self.ctl.pause() } else { self.ctl.resume() }
                set_text(self.parts.get()[3], tr(if self.paused.get() { "Resume" } else { "Pause" }));
            }
            // The window goes when the work has really stopped.
            WM_CLOSE => self.ctl.cancel(),
            WM_COMMAND if w & 0xffff == IDCANCEL as usize => self.ctl.cancel(),
            WM_DESTROY => drop(PARTS.with_borrow_mut(|p| p.remove(&(h as isize)))),
            _ => return None,
        }
        Some(0)
    }
}
