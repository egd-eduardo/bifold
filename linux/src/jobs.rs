//! Work in the background, with progress, pause, cancel and questions.

use bifold_core::i18n::tr;
use bifold_core::t;
use crate::form;
use crate::format::{bytes, count, date};
use crate::ui::{self, row};
use bifold_core::error::{Error, Kind, Result};
use bifold_core::job::{Action, Answer, Event, JobCtl, Progress, Question};
use bifold_core::ops::Report;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use gtk::prelude::*;
use gtk::{glib, pango};

type Outcome = Result<Box<dyn Any + Send>>;
enum News {
    Event(Event),
    Done(Outcome),
}
struct Running {
    title: String,
    ctl: Arc<JobCtl>,
    window: gtk::Window,
    shown: Option<Rc<ProgressWindow>>,
    items: Option<Rc<dyn Fn(serde_json::Value)>>,
    progress: Option<Rc<dyn Fn(&Progress)>>,
    done: Box<dyn FnOnce(Outcome)>,
}
thread_local! {
    static JOBS: RefCell<HashMap<u64, Running>> = RefCell::default();
    pub static HISTORY: RefCell<Vec<[String; 3]>> = RefCell::default();
}
/// Hand something to the main thread, in the order it happened.
fn tell_ui(id: u64, n: News) {
    // Never `invoke`: that may run it on the worker's own thread.
    let mut n = Some(n);
    glib::source::idle_add_full(glib::Priority::DEFAULT, move || {
        n.take().into_iter().for_each(|n| receive(id, n));
        glib::ControlFlow::Break
    });
}

/// How a job shows itself.
pub struct Show {
    /// Window for questions. A progress window opens too, unless `quiet`.
    pub owner: gtk::Window,
    pub quiet: bool,
    pub items: Option<Rc<dyn Fn(serde_json::Value)>>,
    pub progress: Option<Rc<dyn Fn(&Progress)>>,
}
impl Show {
    pub fn over(owner: &gtk::Window) -> Show {
        Show { owner: owner.clone(), quiet: false, items: None, progress: None }
    }
    pub fn quietly(owner: &gtk::Window) -> Show {
        Show { quiet: true, ..Show::over(owner) }
    }
}

pub fn run<T: Any + Send>(title: &str, how: Show, work: impl FnOnce(&JobCtl) -> Result<T> + Send + 'static, done: impl FnOnce(Result<T>) + 'static) -> Arc<JobCtl> {
    let title = tr(title);
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let ctl = Arc::new(JobCtl::new(move |e| tell_ui(id, News::Event(e))));
    let shown = (!how.quiet).then(|| ProgressWindow::open(title, ctl.clone(), &how.owner));
    let window = shown.as_ref().map_or(how.owner, |p| p.window.clone());
    let done = Box::new(move |r: Outcome| done(r.map(|b| *b.downcast::<T>().expect("a job gives what it promised"))));
    JOBS.with_borrow_mut(|j| j.insert(id, Running { title: title.into(), ctl: ctl.clone(), window, shown, items: how.items, progress: how.progress, done }));
    let c = ctl.clone();
    std::thread::spawn(move || {
        let r = catch_unwind(AssertUnwindSafe(|| work(&c))).unwrap_or_else(|_| Err(Error::new(Kind::Io, "Internal error")));
        tell_ui(id, News::Done(r.map(|v| Box::new(v) as Box<dyn Any + Send>)));
    });
    ctl
}
/// Work that has a window of its own is running.
pub fn busy() -> bool {
    JOBS.with_borrow(|j| j.values().any(|r| r.shown.is_some()))
}
pub fn anything() -> bool {
    JOBS.with_borrow(|j| !j.is_empty())
}
pub fn cancel_all() {
    JOBS.with_borrow(|j| j.values().for_each(|r| r.ctl.cancel()));
}

fn receive(id: u64, n: News) {
    match n {
        News::Event(Event::Progress(p)) => {
            let Some((w, f)) = JOBS.with_borrow(|j| j.get(&id).map(|r| (r.shown.clone(), r.progress.clone()))) else { return };
            f.inspect(|f| f(&p));
            w.inspect(|w| w.update(&p));
        }
        News::Event(Event::Items(v)) => {
            JOBS.with_borrow(|j| j.get(&id).and_then(|r| r.items.clone())).inspect(|f| f(v));
        }
        News::Event(Event::Ask(q)) => {
            let Some((w, ctl)) = JOBS.with_borrow(|j| j.get(&id).map(|r| (r.window.clone(), r.ctl.clone()))) else { return };
            w.present();
            ctl.answer(question(&w, &q));
        }
        News::Done(r) => {
            let Some(j) = JOBS.with_borrow_mut(|j| j.remove(&id)) else { return };
            if j.shown.is_some() {
                let outcome = match &r {
                    Ok(v) => match v.downcast_ref::<Report>() {
                        Some(r) if !r.errors.is_empty() => count(r.errors.len() as u64, "problem"),
                        _ => t!("Completed"),
                    },
                    Err(e) if e.is_cancelled() => t!("Cancelled"),
                    Err(e) => e.message.clone(),
                };
                HISTORY.with_borrow_mut(|h| h.insert(0, [date(chrono::Utc::now().timestamp()), j.title.clone(), outcome]));
                j.window.destroy();
            }
            (j.done)(r);
        }
    }
}

fn question(owner: &gtk::Window, q: &Question) -> Answer {
    let name = q.target.rsplit('/').next().unwrap_or(&q.target);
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
pub fn report(owner: &gtk::Window, title: &str, r: &Result<Report>) {
    match r {
        Err(e) if e.is_cancelled() => {}
        Err(e) => form::tell(owner, title, &e.to_string()),
        Ok(r) if !r.errors.is_empty() => {
            let mut t: Vec<_> = r.errors.iter().take(8).map(|e| e.to_string()).collect();
            if r.errors.len() > 8 {
                t.push(t!("… and {} more", r.errors.len() - 8));
            }
            form::tell(owner, title, &t.join("\n"));
        }
        Ok(_) => {}
    }
}

// ---------------------------------------------------------------- progress

struct ProgressWindow {
    window: gtk::Window,
    name: gtk::Label,
    bar: gtk::ProgressBar,
    note: gtk::Label,
}
impl ProgressWindow {
    fn open(title: &str, ctl: Arc<JobCtl>, owner: &gtk::Window) -> Rc<ProgressWindow> {
        let window = gtk::Window::builder().title(title).transient_for(owner).resizable(false).build();
        let line = |t: &str, e| gtk::Label::builder().label(t).xalign(0.0).ellipsize(e).width_chars(52).max_width_chars(52).build();
        let (name, note) = (line(tr("Preparing…"), pango::EllipsizeMode::Middle), line("", pango::EllipsizeMode::End));
        let bar = gtk::ProgressBar::new();
        let (pause, stop) = (gtk::Button::with_label(tr("Pause")), gtk::Button::with_label(tr("Cancel")));
        let buttons = row(8);
        buttons.set_halign(gtk::Align::End);
        buttons.append(&pause);
        buttons.append(&stop);
        let all = ui::column(10);
        ui::margin(&all, 16);
        [name.upcast_ref::<gtk::Widget>(), bar.upcast_ref(), note.upcast_ref(), buttons.upcast_ref()].into_iter().for_each(|w| all.append(w));
        window.set_child(Some(&all));
        let (c, paused) = (ctl.clone(), Cell::new(false));
        pause.connect_clicked(move |b| {
            paused.set(!paused.get());
            if paused.get() { c.pause() } else { c.resume() }
            b.set_label(tr(if paused.get() { "Resume" } else { "Pause" }));
        });
        let c = ctl.clone();
        stop.connect_clicked(move |_| c.cancel());
        // The window goes when the work has really stopped.
        window.connect_close_request(move |_| {
            ctl.cancel();
            glib::Propagation::Stop
        });
        // Short work never shows it.
        let w = window.downgrade();
        glib::timeout_add_local_once(Duration::from_millis(400), move || {
            if let Some(w) = w.upgrade().filter(|w| JOBS.with_borrow(|j| j.values().any(|r| r.window == *w))) {
                w.set_visible(true);
            }
        });
        Rc::new(ProgressWindow { window, name, bar, note })
    }
    fn update(&self, p: &Progress) {
        self.name.set_text(if p.current.is_empty() { &p.phase } else { &p.current });
        let share = if p.bytes_total > 0 { p.bytes_done as f64 / p.bytes_total as f64 } else if p.items_total > 0 { p.items_done as f64 / p.items_total as f64 } else { 0.0 };
        self.bar.set_fraction(share.min(1.0));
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
        self.note.set_text(&t.join("  ·  "));
    }
}
