//! Windows with results: search, duplicates, rename, compare, space, checksums.

use crate::app::{app, finished, open_in, set_clipboard};
use crate::command::{ALL, Key};
use crate::form::{self, Answer, check, choice, confirm, tell, text};
use crate::format::{bytes, count, date};
use crate::jobs::{self, Show};
use crate::panel::{folder, name_of};
use crate::rows::Rows;
use crate::ui;
use crate::{addons, settings, viewer};
use bifold_core::{disguise, history};
use bifold_core::i18n::tr;
use bifold_core::t;
use bifold_core::compare::{self as cmp, Change, CompareOptions, Direction, State, Step};
use bifold_core::criteria::Criteria;
use bifold_core::error::Result;
use bifold_core::job::JobCtl;
use bifold_core::ops::{self, Options};
use bifold_core::search::{Hit, Query};
use bifold_core::tools::{self as core, Algorithm, Case, RenameRule};
use bifold_core::usage::Usage;
use gtk::prelude::*;
use gtk::{gdk, glib, pango};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

type Act = Rc<dyn Fn(&Rc<ListWindow>)>;
/// A list with buttons below it.
pub struct ListWindow {
    pub window: gtk::Window,
    view: gtk::ColumnView,
    model: Rows,
    chosen: gtk::MultiSelection,
    status: gtk::Label,
    rows: Rc<RefCell<Vec<Vec<String>>>>,
    /// The cells on the screen, with their column
    cells: Rc<RefCell<Vec<(usize, gtk::ListItem)>>>,
    /// A column that shows percentages as bars
    bars: Rc<Cell<Option<usize>>>,
    /// Rows to look at first, in red
    pub odd: Rc<RefCell<HashSet<usize>>>,
    buttons: Vec<(gtk::Button, Act)>,
    job: RefCell<Option<Arc<JobCtl>>>,
}
thread_local! { pub static OPEN: RefCell<Vec<Rc<ListWindow>>> = RefCell::default(); }
fn draw(i: usize, x: &gtk::ListItem, rows: &[Vec<String>], bars: Option<usize>, odd: &HashSet<usize>) {
    let t = rows.get(x.position() as usize).and_then(|r| r.get(i)).map_or("", String::as_str);
    let Some(c) = x.child() else { return };
    ui::class(&c, "bifold-odd", odd.contains(&(x.position() as usize)));
    if let Some(l) = c.last_child().and_downcast::<gtk::Label>() {
        l.set_text(t);
    }
    if let Some(b) = c.first_child().and_downcast::<gtk::ProgressBar>() {
        b.set_visible(bars == Some(i));
        b.set_fraction(t.trim_end_matches([' ', '%']).parse::<f64>().unwrap_or(0.0) / 100.0);
    }
}
impl ListWindow {
    /// Columns: title, width, right-aligned.
    fn new(title: &str, columns: &[(&str, i32, bool)], buttons: Vec<(&str, Act)>, open_row: Act) -> Rc<ListWindow> {
        let title = tr(title);
        let wide: i32 = columns.iter().map(|c| c.1).sum();
        let window = gtk::Window::builder().title(title).default_width((wide + 40).clamp(480, 1240)).default_height(520).transient_for(&app().window).destroy_with_parent(true).build();
        let odd = Rc::new(RefCell::new(HashSet::new()));
        let (rows, cells, bars) = (Rc::new(RefCell::new(vec![])), Rc::new(RefCell::new(vec![])), Rc::new(Cell::new(None)));
        let model = Rows::new();
        let chosen = gtk::MultiSelection::new(Some(model.clone()));
        let view = gtk::ColumnView::builder().model(&chosen).build();
        view.add_css_class("bifold-list");
        view.add_css_class("data-table");
        for (i, (t, w, right)) in columns.iter().copied().enumerate() {
            let t = tr(t);
            let f = gtk::SignalListItemFactory::new();
            f.connect_setup(move |_, x| {
                let b = ui::row(8);
                b.add_css_class("bifold-cell");
                b.append(&gtk::ProgressBar::builder().visible(false).hexpand(true).valign(gtk::Align::Center).build());
                b.append(&gtk::Label::builder().xalign(if right { 1.0 } else { 0.0 }).hexpand(right || w != 230).ellipsize(pango::EllipsizeMode::End).build());
                x.downcast_ref::<gtk::ListItem>().expect("a cell").set_child(Some(&b));
            });
            let (r, c, k): (Rc<RefCell<Vec<Vec<String>>>>, Rc<RefCell<Vec<(usize, gtk::ListItem)>>>, _) = (rows.clone(), cells.clone(), bars.clone());
            let o = odd.clone();
            f.connect_bind(move |_, x| {
                let x: &gtk::ListItem = x.downcast_ref().expect("a cell");
                draw(i, x, &r.borrow(), k.get(), &o.borrow());
                c.borrow_mut().push((i, x.clone()));
            });
            let c = cells.clone();
            f.connect_unbind(move |_, x| c.borrow_mut().retain(|c| c.1.upcast_ref::<glib::Object>() != x));
            let c = gtk::ColumnViewColumn::new(Some(t), Some(f));
            c.set_resizable(true);
            c.set_fixed_width(w);
            c.set_expand(i + 1 == columns.len());
            view.append_column(&c);
        }
        let status = gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(pango::EllipsizeMode::End).build();
        let line = ui::row(8);
        ui::margin(&line, 10);
        line.append(&status);
        let close = gtk::Button::with_label(tr("Close"));
        let w = window.downgrade();
        close.connect_clicked(move |_| if let Some(w) = w.upgrade() { w.close() });
        line.append(&close);
        let buttons: Vec<_> = buttons.into_iter().map(|(t, a)| (gtk::Button::with_label(tr(t)), a)).collect();
        buttons.iter().for_each(|b| line.append(&b.0));
        let all = ui::column(0);
        all.append(&gtk::ScrolledWindow::builder().child(&view).vexpand(true).build());
        all.append(&line);
        window.set_child(Some(&all));
        let x = Rc::new(ListWindow { window: window.clone(), view, model, chosen, status, rows, cells, bars, odd, buttons, job: RefCell::default() });
        for (i, (b, _)) in x.buttons.iter().enumerate() {
            let y = Rc::downgrade(&x);
            b.connect_clicked(move |_| {
                // After the click is over, because it may ask or close the window.
                let y = y.clone();
                glib::idle_add_local_once(move || if let Some(y) = y.upgrade() { y.press(i) });
            });
        }
        let y = Rc::downgrade(&x);
        x.view.connect_activate(move |_, _| {
            let (y, f) = (y.clone(), open_row.clone());
            glib::idle_add_local_once(move || if let Some(y) = y.upgrade().filter(|y| !y.selected().is_empty()) { f(&y) });
        });
        let k = gtk::EventControllerKey::new();
        let w = window.downgrade();
        k.connect_key_pressed(move |_, k, _, _| {
            if k != gdk::Key::Escape {
                return glib::Propagation::Proceed;
            }
            if let Some(w) = w.upgrade() { w.close() }
            glib::Propagation::Stop
        });
        window.add_controller(k);
        let y = Rc::downgrade(&x);
        window.connect_close_request(move |w| {
            if let Some(j) = y.upgrade().and_then(|y| y.job.take()) {
                j.cancel();
            }
            OPEN.with_borrow_mut(|o| o.retain(|x| x.window != *w));
            glib::Propagation::Proceed
        });
        OPEN.with_borrow_mut(|o| o.push(x.clone()));
        window.present();
        x.view.grab_focus();
        x
    }
    pub fn rows(&self) -> Vec<Vec<String>> {
        self.rows.borrow().clone()
    }
    fn show(&self) {
        self.model.resize(self.rows.borrow().len());
        self.cells.borrow().iter().for_each(|(i, x)| draw(*i, x, &self.rows.borrow(), self.bars.get(), &self.odd.borrow()));
    }
    fn set(&self, v: Vec<Vec<String>>) {
        self.rows.replace(v);
        self.show();
        self.chosen.unselect_all();
    }
    fn add(&self, v: Vec<Vec<String>>) {
        self.rows.borrow_mut().extend(v);
        self.show();
    }
    pub fn note(&self, s: &str) {
        self.status.set_text(tr(s));
    }
    fn selected(&self) -> Vec<usize> {
        let s = self.chosen.selection();
        (0..s.size()).map(|i| s.nth(i as u32) as usize).collect()
    }
    pub fn select(&self, i: usize) {
        if i < self.rows.borrow().len() {
            self.chosen.select_item(i as u32, true);
            self.view.scroll_to(i as u32, None, gtk::ListScrollFlags::FOCUS, None);
        }
    }
    pub fn press(self: &Rc<Self>, i: usize) {
        let a = self.buttons[i].1.clone();
        a(self);
    }
    pub fn close(&self) {
        self.window.close();
    }
    /// Work whose progress shows in this window; closing it cancels.
    fn work<T: std::any::Any + Send>(self: &Rc<Self>, items: Option<Rc<dyn Fn(serde_json::Value)>>, f: impl FnOnce(&JobCtl) -> Result<T> + Send + 'static, done: impl FnOnce(&Rc<ListWindow>, T) + 'static) {
        let (x, y) = (self.clone(), self.clone());
        let progress = Rc::new(move |p: &bifold_core::job::Progress| if x.job.borrow().is_some() { x.note(&format!("{}…  {}", p.phase, p.current)) });
        let c = jobs::run("", Show { items, progress: Some(progress), ..Show::quietly(&self.window) }, f, move |r| {
            // Closed meanwhile
            if y.job.take().is_none() {
                return;
            }
            match r {
                Ok(v) => done(&y, v),
                Err(e) => y.note(&e.to_string()),
            }
        });
        self.job.replace(Some(c));
    }
}
fn act(f: impl Fn(&Rc<ListWindow>) + 'static) -> Act {
    Rc::new(f)
}
fn nothing() -> Act {
    act(|_| {})
}
fn show_main() {
    let a = app();
    a.window.present();
    a.activate(a.side.get());
}
/// Show an item in the active panel.
fn reveal(p: &Path) {
    let a = app();
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned());
    a.panel().go(folder(p.parent().unwrap_or(p)), name);
    a.window.present();
    a.activate(a.side.get());
}
/// The path in a row: a folder and a name in the first two columns.
fn row_path(x: &ListWindow, i: usize) -> PathBuf {
    let r = &x.rows.borrow()[i];
    Path::new(&r[1]).join(&r[0])
}
fn reveal_row() -> Act {
    act(|x| if let Some(i) = x.selected().first() { reveal(&row_path(x, *i)) })
}

// ---------------------------------------------------------------- search

pub fn find(root: PathBuf) {
    let f = vec![
        text("Look in:", root.display().to_string()), text("Names:", "*"), text("Containing text:", ""), check("The text is a regular expression", false), check("Match upper and lower case", false),
        check("Look into hidden folders", settings::with(|s| s.show_hidden)), check("Look at names inside archives", false), text("At least (KB):", ""), text("At most (KB):", ""), text("Changed in the last (days):", ""),
    ];
    let Some(a) = form::ask(&app().window, "Find Files", "", f, &["Find", "Cancel"]) else { return };
    let number = |i: usize| a.text(i).trim().parse::<u64>().ok();
    let pattern = match a.text(1).trim() {
        "*.*" | "*" => String::new(),
        s => s.to_string(),
    };
    let q = Query {
        roots: vec![a.text(0).trim().into()],
        criteria: Criteria { pattern, min_size: number(7).map(|n| n << 10), max_size: number(8).map(|n| n << 10), after: number(9).map(|d| bifold_core::clock::now() - (d.min(1 << 20) as i64) * 86400), ..Criteria::default() },
        text: a.text(2).into(), text_regex: a.on(3), text_case_sensitive: a.on(4), include_hidden: a.on(5), in_archives: a.on(6), ..Query::default()
    };
    let (root, found) = (PathBuf::from(a.text(0).trim()), Rc::new(RefCell::new((Vec::<PathBuf>::new(), 0u64))));
    let f = found.clone();
    let list = act(move |x| {
        let f = f.borrow();
        match bifold_core::found::keep(&root, &f.0) {
            Ok(l) => {
                if f.1 > 0 {
                    x.note(&t!("{} inside archives cannot be listed in a panel.", count(f.1, "result")));
                }
                show_main();
                app().panel().go(l, None);
            }
            Err(e) => tell(&x.window, "The results could not be listed", &e.to_string()),
        }
    });
    let x = ListWindow::new("Find Files", &[("Name", 220, false), ("Folder", 380, false), ("Size", 80, true), ("Date modified", 160, false), ("Text", 260, false)], vec![
        ("View", act(|x| if let Some(i) = x.selected().first() { viewer::show(&row_path(x, *i)) })), ("Go to File", reveal_row()), ("List All in Panel", list),
    ], reveal_row());
    x.buttons[2].0.set_sensitive(false);
    let y = x.clone();
    let items = Rc::new(move |v: serde_json::Value| {
        let hits: Vec<Hit> = serde_json::from_value(v).unwrap_or_default();
        let mut f = found.borrow_mut();
        for h in &hits {
            if h.inner.is_some() { f.1 += 1 } else { f.0.push(h.path.clone().into()) }
        }
        y.buttons[2].0.set_sensitive(!f.0.is_empty());
        y.add(hits.into_iter().map(|h| {
            let p = Path::new(&h.path);
            let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let up = p.parent().unwrap_or(p).display().to_string();
            let line = h.inner.map(|i| t!("in the archive: {}", i)).or_else(|| h.snippet.map(|s| format!("{}: {}", h.line.unwrap_or(0), s.trim())));
            vec![name, up, if h.is_dir { String::new() } else { bytes(h.size) }, date(h.mtime), line.unwrap_or_default()]
        }).collect());
    });
    x.work(Some(items), move |c| bifold_core::search::search(c, &q), |x, s| {
        let mut t = t!("{} found, {} looked at", count(s.hits, "item"), s.scanned);
        if s.unreadable > 0 {
            t += &t!(", {} could not be read", s.unreadable);
        }
        x.note(&t);
    });
}
pub fn duplicates(root: PathBuf) {
    let sizes: Rc<RefCell<Vec<usize>>> = Rc::default();
    let s = sizes.clone();
    let recycle = act(move |x| {
        let sel = x.selected();
        if sel.is_empty() {
            return;
        }
        let h = &x.window;
        // Never every copy of something at once.
        let g = s.borrow().clone();
        if sel.iter().any(|i| (0..g.len()).filter(|k| g[*k] == g[*i]).all(|k| sel.contains(&k))) {
            return tell(h, "Keep at least one copy", "All copies of a file are selected. Leave out the one you want to keep.");
        }
        let paths: Vec<_> = sel.iter().map(|i| row_path(x, *i)).collect();
        if confirm(h, &t!("Move {} to the Trash?", count(paths.len() as u64, "file")), "At least one copy of each file stays.", "Move to Trash") {
            let (x, s) = (x.clone(), s.clone());
            app().job("Move duplicates to the Trash", move |c| ops::delete(c, &paths, false, &Options::default()), move |r| {
                let keep: Vec<bool> = (0..x.rows.borrow().len()).map(|i| row_path(&x, i).exists()).collect();
                let left = |i: &usize| keep[*i];
                let rows = (0..keep.len()).filter(left).map(|i| x.rows.borrow()[i].clone()).collect();
                let groups = (0..keep.len()).filter(left).map(|i| s.borrow()[i]).collect();
                s.replace(groups);
                x.set(rows);
                finished("Not everything was moved", r);
            });
        }
    });
    let x = ListWindow::new(&t!("Duplicates in “{}”", name_of(&folder(&root))), &[("Name", 240, false), ("Folder", 420, false), ("Size", 90, true), ("Group", 60, true)], vec![("Move to Trash…", recycle), ("Go to File", reveal_row())], reveal_row());
    let hidden = settings::with(|s| s.show_hidden);
    x.work(None, move |c| core::duplicates(c, &[root], 1, hidden), move |x, v| {
        let waste: u64 = v.iter().map(|d| d.size * (d.paths.len() as u64 - 1)).sum();
        let mut rows = vec![];
        for (i, d) in v.iter().enumerate() {
            for p in &d.paths {
                let p = Path::new(p);
                rows.push(vec![p.file_name().unwrap_or_default().to_string_lossy().into_owned(), p.parent().unwrap_or(p).display().to_string(), bytes(d.size), (i + 1).to_string()]);
                sizes.borrow_mut().push(i);
            }
        }
        x.set(rows);
        x.note(&if v.is_empty() { t!("There are no duplicates.") } else { t!("{} of identical files. {} could be freed.", count(v.len() as u64, "group"), bytes(waste)) });
    });
}

// ---------------------------------------------------------------- space

pub fn usage(root: PathBuf) {
    /// Everything found, and the way to the folder that is shown.
    type Found = Rc<RefCell<(Option<Usage>, Vec<usize>)>>;
    fn at<'a>(all: &'a Usage, way: &[usize]) -> &'a Usage {
        way.iter().fold(all, |u, i| &u.items[*i])
    }
    fn show_it(x: &ListWindow, f: &Found) {
        let f = f.borrow();
        let Some(all) = &f.0 else { return };
        let u = at(all, &f.1);
        let share = |n: u64| format!("{} %", (n as u128 * 100).checked_div(u.size as u128).unwrap_or(0));
        let mut v: Vec<_> = u.items.iter().map(|i| vec![format!("{}{}", i.name, if i.dir { "/" } else { "" }), bytes(i.size), share(i.size), i.files.to_string()]).collect();
        if u.rest_count > 0 {
            v.push(vec![count(u.rest_count, "smaller item"), bytes(u.rest_size), share(u.rest_size), String::new()]);
        }
        x.set(v);
        x.select(0);
        x.note(&format!("{}: {} in {}{}", path(all, &f.1).display(), bytes(u.size), count(u.files, "file"), if u.unreadable > 0 { t!(". {} could not be read", count(u.unreadable, "folder")) } else { String::new() }));
    }
    fn path(all: &Usage, way: &[usize]) -> PathBuf {
        let (mut p, mut u) = (PathBuf::from(&all.name), all);
        for i in way {
            u = &u.items[*i];
            p.push(&u.name);
        }
        p
    }
    let f: Found = Rc::default();
    let (a, b, c, d) = (f.clone(), f.clone(), f.clone(), f.clone());
    let enter = act(move |x| {
        let Some(i) = x.selected().first().copied() else { return };
        let can = a.borrow().0.as_ref().is_some_and(|all| at(all, &a.borrow().1).items.get(i).is_some_and(|u| u.dir && !u.items.is_empty()));
        if can {
            a.borrow_mut().1.push(i);
            show_it(x, &a);
        }
    });
    let up = act(move |x| {
        let from = b.borrow_mut().1.pop();
        show_it(x, &b);
        x.select(from.unwrap_or(0));
    });
    let go = act(move |x| {
        let Some(i) = x.selected().first().copied() else { return };
        let p = {
            let f = c.borrow();
            let Some(all) = f.0.as_ref().filter(|all| i < at(all, &f.1).items.len()) else { return };
            path(all, &[&f.1[..], &[i]].concat())
        };
        reveal(&p);
    });
    let x = ListWindow::new(&t!("Space used by “{}”", name_of(&folder(&root))), &[("Name", 300, false), ("Size", 90, true), ("Share", 230, false), ("Files", 80, true)], vec![("Enclosing Folder", up), ("Go to Item", go)], enter);
    x.bars.set(Some(2));
    x.work(None, move |c| bifold_core::usage::usage(c, &root), move |x, u| {
        d.replace((Some(u), vec![]));
        show_it(x, &d);
    });
}

// ---------------------------------------------------------------- compare

pub fn compare(left: PathBuf, right: PathBuf) {
    let message = t!("Left:  {}\nRight:  {}\n\nNothing changes until you have seen the list.", left.display(), right.display());
    let f = vec![
        choice("Afterwards:", &["Newer files go both ways", "Right is identical to left", "Left is identical to right", "Right has everything from left", "Left has everything from right"], 0),
        check("Include subfolders", true), check("Compare content, not only size and date", false), check("Include hidden files", false),
    ];
    let Some(a) = form::ask(&app().window, "Compare and Synchronise", &message, f, &["Compare", "Cancel"]) else { return };
    let direction = [Direction::Both, Direction::MirrorRight, Direction::MirrorLeft, Direction::UpdateRight, Direction::UpdateLeft][a.at(0)];
    let o = CompareOptions { recursive: a.on(1), content: a.on(2), include_hidden: a.on(3), ..CompareOptions::default() };
    let steps: Rc<RefCell<Vec<Step>>> = Rc::default();
    fn rows(v: &[Step]) -> Vec<Vec<String>> {
        let side = |s: &Option<cmp::Side>| s.as_ref().map(|s| if s.is_dir { t!("folder") } else { format!("{}, {}", bytes(s.size), date(s.mtime)) }).unwrap_or_default();
        v.iter().map(|s| {
            let c = match s.change {
                Change::None => "–",
                Change::CopyRight => tr("→ copy"),
                Change::CopyLeft => tr("← copy"),
                Change::DeleteLeft => tr("delete left"),
                Change::DeleteRight => tr("delete right"),
            };
            vec![s.pair.rel.clone(), side(&s.pair.left), c.into(), side(&s.pair.right)]
        }).collect()
    }
    let (s, t, u) = (steps.clone(), steps.clone(), steps.clone());
    let skip = act(move |x| {
        let sel = x.selected();
        sel.iter().for_each(|i| s.borrow_mut()[*i].change = Change::None);
        x.set(rows(&s.borrow()));
    });
    let (l, r) = (left.clone(), right.clone());
    let go = act(move |x| {
        let v: Vec<_> = t.borrow().iter().filter(|s| s.change != Change::None).cloned().collect();
        let n = |f: fn(&Change) -> bool| v.iter().filter(|s| f(&s.change)).count() as u64;
        let (copies, deletes) = (n(|c| matches!(c, Change::CopyLeft | Change::CopyRight)), n(|c| matches!(c, Change::DeleteLeft | Change::DeleteRight)));
        let h = &x.window;
        if v.is_empty() {
            return tell(h, "There is nothing to do", "The folders match, or every item is skipped.");
        }
        let m = t!("{} will be copied, replacing older versions.\n{} will go to the Trash.", count(copies, "item"), count(deletes, "item"));
        if confirm(h, "Synchronise the folders?", &m, "Synchronise") {
            let (l, r, x) = (l.clone(), r.clone(), x.clone());
            app().job("Synchronise", move |c| cmp::synchronise(c, &l, &r, &v, false), move |r| {
                x.close();
                finished("Not everything was synchronised", r);
            });
        }
    });
    let x = ListWindow::new("Compare and Synchronise", &[("Item", 330, false), ("Left", 250, false), ("Change", 100, false), ("Right", 250, false)], vec![("Skip Selected", skip), ("Synchronise…", go)], nothing());
    x.work(None, move |c| cmp::compare_dirs(c, &left, &right, &o), move |x, v| {
        let total = v.len() as u64;
        let list: Vec<_> = v.into_iter().filter(|p| p.state != State::Same).map(|p| Step { change: cmp::propose(p.state, direction), pair: p }).collect();
        x.set(rows(&list));
        x.note(&t!("{} compared, {} differ", count(total, "item"), list.len()));
        u.replace(list);
    });
}

// ---------------------------------------------------------------- rename

/// The rule from the fields of its form.
pub fn rule(v: &[String]) -> RenameRule {
    let n = |i: usize, d: i64| v[i].trim().parse().unwrap_or(d);
    RenameRule {
        name: v[0].clone(), ext: v[1].clone(), find: v[2].clone(), replace: v[3].clone(), regex: v[4] == "1", case_sensitive: false,
        case: [Case::Keep, Case::Lower, Case::Upper, Case::Title][n(5, 0).clamp(0, 3) as usize], start: n(6, 1), step: n(7, 1), digits: n(8, 1).clamp(1, 20) as usize,
    }
}
pub fn batch_rename(paths: Vec<PathBuf>, r: RenameRule) {
    let f = vec![
        text("Name:", &r.name), text("Extension:", &r.ext), text("Find:", &r.find), text("Replace with:", &r.replace), check("Find is a regular expression", r.regex),
        choice("Letters:", &["Keep", "lower case", "UPPER CASE", "Title Case"], r.case as usize), text("Counter starts at:", r.start.to_string()), text("Step:", r.step.to_string()), text("Digits:", r.digits.to_string()),
    ];
    let help = "[N] name, [N1-5] part of it, [E] extension, [C] counter, [P] folder, [Y] [M] [D] [h] [m] [s] date and time of change.";
    let Some(a) = form::ask(&app().window, &t!("Rename {}", count(paths.len() as u64, "item")), help, f, &["Preview", "Cancel"]) else { return };
    let values = |a: &Answer| (0..9).map(|i| a.text(i).to_string()).collect::<Vec<_>>();
    let r = rule(&values(&a));
    let v = match core::preview_rename(&paths, &r) {
        Ok(v) => v,
        Err(e) => return tell(&app().window, "The rule is not valid", &e.to_string()),
    };
    let bad = v.iter().filter(|x| x.error.is_some()).count();
    let (p, q) = (paths.clone(), r.clone());
    let again = act(move |x| {
        x.close();
        batch_rename(p.clone(), q.clone());
    });
    let go = act(move |x| {
        match core::batch_rename(&paths, &r) {
            Ok(_) => x.close(),
            Err(e) => tell(&x.window, "Nothing was renamed", &e.to_string()),
        }
        app().refresh();
    });
    let x = ListWindow::new("Rename Preview", &[("Old name", 300, false), ("New name", 300, false), ("Problem", 200, false)], vec![("Change Rule…", again), ("Rename", go)], nothing());
    x.set(v.into_iter().map(|r| vec![r.old, r.new, r.error.unwrap_or_default()]).collect());
    x.note(&if bad > 0 { t!("{} cannot be renamed like this.", count(bad as u64, "item")) } else { t!("Nothing has been renamed yet.") });
    x.buttons[1].0.set_sensitive(bad == 0);
}

// ---------------------------------------------------------------- checksums

fn sums(title: &str, buttons: Vec<(&str, Act)>) -> Rc<ListWindow> {
    ListWindow::new(title, &[("Name", 220, false), ("Folder", 260, false), ("Checksum", 460, false), ("Result", 110, false)], buttons, reveal_row())
}
fn sum_rows(v: Vec<core::Sum>) -> Vec<Vec<String>> {
    v.into_iter().map(|s| {
        let p = Path::new(&s.path);
        let result = s.error.unwrap_or_else(|| match s.ok {
            Some(true) => t!("matches"),
            Some(false) => "DIFFERENT".into(),
            None => String::new(),
        });
        vec![p.file_name().unwrap_or_default().to_string_lossy().into_owned(), p.parent().unwrap_or(p).display().to_string(), s.sum.unwrap_or_default(), result]
    }).collect()
}
pub fn checksums(paths: Vec<PathBuf>) {
    let kinds = [("SHA-256", Algorithm::Sha256, "sha256"), ("SHA-512", Algorithm::Sha512, "sha512"), ("SHA-1", Algorithm::Sha1, "sha1"), ("MD5", Algorithm::Md5, "md5"), ("CRC32", Algorithm::Crc32, "sfv")];
    let Some(a) = form::ask(&app().window, "Checksums", "", vec![choice("Type:", &kinds.map(|k| k.0), 0)], &["Calculate", "Cancel"]) else { return };
    let (_, algorithm, ext) = kinds[a.at(0)];
    let base = app().panel().at().path;
    let lines = move |x: &ListWindow| -> String {
        x.rows.borrow().iter().filter(|r| !r[2].is_empty()).map(|r| {
            let p = Path::new(&r[1]).join(&r[0]);
            let name = p.strip_prefix(&base).unwrap_or(&p).display().to_string();
            if ext == "sfv" { format!("{name} {}\n", r[2]) } else { format!("{} *{name}\n", r[2]) }
        }).collect()
    };
    let (l, dir) = (lines.clone(), app().panel().at().path);
    let copy = act(move |x| set_clipboard(&l(x)));
    let save = act(move |x| {
        let h = &x.window;
        let Some(a) = form::ask(h, "Save Checksums", "", vec![text("File:", dir.join(format!("checksums.{ext}")).display().to_string())], &["Save", "Cancel"]) else { return };
        let p = dir.join(a.text(0).trim());
        if p.exists() && !confirm(h, "Replace the existing file?", &p.display().to_string(), "Replace") {
            return;
        }
        if let Err(e) = bifold_core::store::write_atomic(&p, lines(x).as_bytes()) {
            tell(h, "The file was not saved", &e.to_string());
        }
        app().refresh();
    });
    let x = sums(&t!("{} checksums", kinds[a.at(0)].0), vec![("Copy", copy), ("Save…", save)]);
    x.work(None, move |c| core::checksums(c, &paths, algorithm), |x, v| {
        x.note(&count(v.len() as u64, "file"));
        x.set(sum_rows(v));
    });
}
pub fn verify(list: PathBuf) {
    let x = sums(&t!("Verify “{}”", name_of(&folder(&list))), vec![]);
    x.work(None, move |c| core::verify(c, &list), |x, v| {
        let bad = v.iter().filter(|s| s.ok != Some(true)).count();
        x.note(&if bad == 0 { t!("All {} match.", count(v.len() as u64, "file")) } else { t!("{} of {} do not match or are missing.", bad, count(v.len() as u64, "file")) });
        x.set(sum_rows(v));
    });
}

// ---------------------------------------------------------------- lists

/// What files really contain, compared with what their names say.
pub fn inspect(paths: Vec<PathBuf>) {
    let found: Rc<RefCell<Vec<PathBuf>>> = Rc::default();
    let f = found.clone();
    let show = act(move |x| if let Some(p) = x.selected().first().and_then(|i| f.borrow().get(*i).cloned()) { reveal(&p) });
    let x = ListWindow::new("Names and Types", &[("Name", 220, false), ("What does not fit", 340, false), ("Content", 170, false), ("Folder", 260, false)], vec![("Show in Panel", show.clone())], show);
    x.note("Looking at files…");
    x.work(None, move |c| disguise::inspect(c, &paths), move |x, v| {
        let odd = v.findings.iter().filter(|f| !f.reasons.is_empty()).count();
        let mut note = t!("{} looked at, {} with something unusual", count(v.files, "file"), crate::format::number(odd as u64));
        if v.unread > 0 {
            note += &format!(" · {}", t!("{} could not be read", count(v.unread, "item")));
        }
        x.note(&note);
        x.odd.replace(v.findings.iter().enumerate().filter(|(_, f)| f.danger).map(|x| x.0).collect());
        found.replace(v.findings.iter().map(|f| f.path.clone().into()).collect());
        x.set(v.findings.iter().map(|f| {
            let p = folder(&f.path);
            vec![
                disguise::shown(&name_of(&p)), if f.reasons.is_empty() { t!("Nothing unusual") } else { f.reasons.join(". ") }, if f.content.is_empty() { t!("Not recognised") } else { f.content.clone() },
                p.path.parent().map(|p| p.display().to_string()).unwrap_or_default(),
            ]
        }).collect());
    });
}
/// The person's own commands.
pub fn addons() {
    let fill = |x: &Rc<ListWindow>| {
        let v = settings::with(|s| s.addons.clone());
        let about: Vec<_> = v.iter().map(bifold_core::addons::about).collect();
        x.odd.replace(about.iter().enumerate().filter(|(_, a)| a.problem.is_some()).map(|x| x.0).collect());
        x.set(v.iter().zip(about).map(|(a, b)| {
            vec![a.name.clone(), tr(if a.on { "Yes" } else { "No" }).into(), b.problem.unwrap_or(b.runs), b.receives, Key::parse(&a.key).map(|k| k.display()).unwrap_or_default()]
        }).collect());
        x.note(&if v.is_empty() { t!("Your own commands start a program with the files you selected.") } else { count(v.len() as u64, "command") });
    };
    let chosen = |x: &Rc<ListWindow>| -> Vec<_> { x.selected().iter().filter_map(|i| settings::with(|s| s.addons.get(*i).cloned())).collect() };
    let add = act(move |x| {
        addons::edit(&x.window, None, false);
        fill(x);
    });
    let edit = act(move |x| if let Some(a) = chosen(x).first() {
        addons::edit(&x.window, Some(a.clone()), false);
        fill(x);
    });
    let turn = act(move |x| if let Some(a) = chosen(x).first() {
        addons::toggle(&x.window, a);
        fill(x);
    });
    let remove = act(move |x| {
        addons::remove(&x.window, &chosen(x));
        fill(x);
    });
    let x = ListWindow::new("Add-ons", &[("Name", 150, false), ("On", 60, false), ("Runs", 380, false), ("Receives", 200, false), ("Keys", 110, false)],
        vec![("Add…", add), ("Edit…", edit.clone()), ("Switch On or Off", turn), ("Remove…", remove)], edit);
    fill(&x);
}
pub fn history() {
    let list: Rc<RefCell<Vec<history::Shown>>> = Rc::default();
    let fill = {
        let list = list.clone();
        Rc::new(move |x: &Rc<ListWindow>| {
            let v = history::list();
            x.set(v.iter().map(|e| vec![date(e.time), e.title.clone(), e.result.clone()]).collect());
            let kept: u64 = v.iter().map(|e| e.kept).sum();
            x.note(&if kept > 0 { t!("Replaced files kept for undoing: {}", bytes(kept)) } else { count(v.len() as u64, "operation") });
            list.replace(v);
        })
    };
    let chosen = |list: &RefCell<Vec<history::Shown>>, x: &Rc<ListWindow>| x.selected().first().and_then(|i| list.borrow().get(*i).cloned());
    let (l, f) = (list.clone(), fill.clone());
    let undo = act(move |x| match chosen(&l, x) {
        Some(e) if e.can_undo => {
            let (f, y) = (f.clone(), x.clone());
            app().undo(&x.window, &e, move || if OPEN.with_borrow(|o| o.iter().any(|x| Rc::ptr_eq(x, &y))) { f(&y) });
        }
        Some(_) => tell(&x.window, "This cannot be undone", ""),
        None => tell(&x.window, "Select an operation to see more about it.", ""),
    });
    let (l, f) = (list.clone(), fill.clone());
    let go_on = act(move |x| match chosen(&l, x) {
        Some(e) if e.can_continue => {
            let (f, y) = (f.clone(), x.clone());
            app().resume(&e, move || if OPEN.with_borrow(|o| o.iter().any(|x| Rc::ptr_eq(x, &y))) { f(&y) });
        }
        Some(_) => tell(&x.window, "This operation cannot be continued", ""),
        None => tell(&x.window, "Select an operation to see more about it.", ""),
    });
    let f = fill.clone();
    let clear = act(move |x| {
        if confirm(&x.window, "Clear the history?", "Your files stay as they are, but nothing done so far can be undone any more. Replaced files that were kept are deleted.", "Clear") {
            history::clear();
            f(x);
        }
    });
    let more = act(move |x| if let Some(e) = chosen(&list, x) {
        let mut v = vec![format!("{}  ·  {}", date(e.time), e.result)];
        v.extend((!e.from.is_empty()).then(|| t!("From: {}", e.from)));
        v.extend((!e.to.is_empty()).then(|| t!("To: {}", e.to)));
        v.extend((e.kept > 0).then(|| t!("Replaced files kept for undoing: {}", bytes(e.kept))));
        v.extend(e.can_continue.then(|| t!("Continue does the rest. What arrived already is not copied again.")));
        v.extend(e.problems.iter().take(8).cloned());
        tell(&x.window, &e.title, &v.join("\n"));
    });
    let x = ListWindow::new("Operation History", &[("Time", 160, false), ("Operation", 420, false), ("Result", 240, false)], vec![("Clear History…", clear), ("Continue", go_on), ("Undo…", undo)], more);
    fill(&x);
}
pub fn shortcuts() {
    let own = settings::with(|s| s.shortcuts.clone());
    let change = act(|_| {
        // The file exists once something has been saved.
        app().save();
        let f = settings::file();
        open_in(&settings::with(|s| s.editor.clone()), &f);
    });
    let x = ListWindow::new("Keyboard Shortcuts", &[("Command", 230, false), ("Keys", 200, false), ("What it does", 420, false), ("Name in the settings file", 150, false)], vec![("Open Settings File", change)], nothing());
    x.set(ALL.iter().map(|c| vec![c.title().trim_end_matches('…').into(), c.keys(&own).iter().map(|k| k.display()).collect::<Vec<_>>().join(",  "), c.explanation().into(), c.name().into()]).collect());
    x.note("Example for the settings file:  \"shortcuts\": { \"makeDir\": [\"ctrl+n\"] }");
}
pub fn close_all() {
    for x in OPEN.with_borrow(|o| o.clone()) {
        x.close();
    }
}
