//! Windows with results: search, duplicates, rename, compare, space, checksums.

use bifold_core::{disguise, history};
use bifold_core::i18n::tr;
use bifold_core::t;
use crate::app::{app, finished, home, set_clipboard, shell};
use crate::command::{ALL, Key};
use crate::form::{self, Answer, check, choice, confirm, tell, text};
use crate::format::{bytes, count, date};
use crate::jobs::{self, HWND2, Show};
use crate::panel::{folder, name_of};
use crate::win::*;
use crate::{addons, settings, viewer};
use bifold_core::admin::Task;
use bifold_core::compare::{self as cmp, Change, CompareOptions, Direction, State, Step};
use bifold_core::criteria::Criteria;
use bifold_core::error::Result;
use bifold_core::job::JobCtl;
use bifold_core::ops::{self, Options};
use bifold_core::search::{Hit, Query};
use bifold_core::tools::{self as core, Algorithm, Case, RenameRule};
use bifold_core::usage::Usage;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

type Act = Rc<dyn Fn(&Rc<ListWindow>)>;
/// A list with buttons below it.
pub struct ListWindow {
    pub window: Cell<HWND>,
    list: Cell<HWND>,
    status: Cell<HWND>,
    rows: RefCell<Vec<Vec<String>>>,
    /// A column that shows percentages as bars
    bars: Cell<Option<i32>>,
    /// Rows to look at first, in red
    pub odd: RefCell<HashSet<usize>>,
    buttons: Vec<(HWND, Act)>,
    open: Act,
    job: RefCell<Option<Arc<JobCtl>>>,
    me: RefCell<std::rc::Weak<ListWindow>>,
}
thread_local! { pub static OPEN: RefCell<Vec<Rc<ListWindow>>> = RefCell::default(); }
struct Shell(Rc<RefCell<Option<Rc<ListWindow>>>>);
impl Handler for Shell {
    fn message(&self, h: HWND, m: u32, w: usize, l: isize) -> Option<isize> {
        let x = self.0.borrow().clone()?;
        if m == WM_DESTROY {
            // The two hold each other; this lets go.
            self.0.take();
        }
        x.message(h, m, w, l)
    }
}
impl ListWindow {
    /// Columns: title, width, right-aligned.
    fn new(title: &str, columns: &[(&str, i32, bool)], buttons: Vec<(&str, Act)>, open_row: Act) -> Rc<ListWindow> {
        let title = tr(title);
        let slot = Rc::new(RefCell::new(None));
        let wide = columns.iter().map(|c| c.1).sum::<i32>() + 70;
        let h = open(Rc::new(Shell(slot.clone())), title, WS_OVERLAPPEDWINDOW, WS_EX_CONTROLPARENT, app().window.get(), (wide.clamp(560, 1100), 520));
        let list = create("SysListView32", "", LVS_REPORT | LVS_OWNERDATA | LVS_SHOWSELALWAYS | WS_TABSTOP, WS_EX_CLIENTEDGE, h, 1);
        style(list, "Explorer");
        send(list, LVM_SETEXTENDEDLISTVIEWSTYLE, 0, (LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER) as isize);
        for (i, c) in columns.iter().enumerate() {
            add_column(list, i, tr(c.0), c.1, c.2);
        }
        let status = create("STATIC", "", SS_NOPREFIX | SS_ENDELLIPSIS, 0, h, 0);
        let buttons = buttons.into_iter().enumerate().map(|(i, (t, a))| (create("BUTTON", tr(t), WS_TABSTOP, 0, h, 100 + i), a)).collect();
        let x = Rc::new(ListWindow { window: Cell::new(h), list: Cell::new(list), status: Cell::new(status), rows: RefCell::default(), bars: Cell::new(None), odd: RefCell::default(), buttons, open: open_row, job: RefCell::default(), me: RefCell::default() });
        x.me.replace(Rc::downgrade(&x));
        slot.replace(Some(x.clone()));
        OPEN.with_borrow_mut(|o| o.push(x.clone()));
        x.layout();
        show(h, true);
        focus(list);
        x
    }
    fn layout(&self) {
        let h = self.window.get();
        let (r, p) = (client(h), |v| px(h, v));
        let y = r.bottom - p(40);
        place(self.list.get(), p(10), p(10), r.right - p(20), y - p(20));
        let mut x = r.right - p(10);
        for (b, _) in self.buttons.iter().rev() {
            let n = (text_width(h, &crate::win::text(*b)) + p(26)).max(p(84));
            x -= n;
            place(*b, x, y + p(2), n, p(27));
            x -= p(8);
        }
        place(self.status.get(), p(12), y + p(7), x - p(16), p(18));
        redraw(h);
    }
    pub fn rows(&self) -> Vec<Vec<String>> {
        self.rows.borrow().clone()
    }
    fn set(&self, v: Vec<Vec<String>>) {
        let n = v.len();
        self.rows.replace(v);
        send(self.list.get(), LVM_SETITEMCOUNT, n, 0);
        redraw(self.list.get());
    }
    fn add(&self, v: Vec<Vec<String>>) {
        self.rows.borrow_mut().extend(v);
        send(self.list.get(), LVM_SETITEMCOUNT, self.rows.borrow().len(), LVSICF_NOSCROLL as isize);
    }
    pub fn note(&self, s: &str) {
        set_text(self.status.get(), tr(s));
    }
    fn selected(&self) -> Vec<usize> {
        let mut v = vec![];
        let mut at = -1;
        while let Some(i) = next_item(self.list.get(), at, LVNI_SELECTED) {
            v.push(i);
            at = i as isize;
        }
        v
    }
    pub fn select(&self, i: usize) {
        set_state(self.list.get(), -1, 0, LVIS_SELECTED);
        set_state(self.list.get(), i as isize, LVIS_SELECTED | LVIS_FOCUSED, LVIS_SELECTED | LVIS_FOCUSED);
    }
    pub fn press(&self, i: usize) {
        let (me, a) = (self.me.borrow().upgrade(), self.buttons[i].1.clone());
        me.inspect(|m| a(m));
    }
    pub fn close(&self) {
        send(self.window.get(), WM_CLOSE, 0, 0);
    }
    /// Work whose progress shows in this window; closing it cancels.
    fn work<T: std::any::Any + Send>(self: &Rc<Self>, items: Option<Rc<dyn Fn(serde_json::Value)>>, f: impl FnOnce(&JobCtl) -> Result<T> + Send + 'static, done: impl FnOnce(&Rc<ListWindow>, T) + 'static) {
        let (x, y) = (self.clone(), self.clone());
        let progress = Rc::new(move |p: &bifold_core::job::Progress| if x.job.borrow().is_some() { x.note(&format!("{}…  {}", p.phase, p.current)) });
        let c = jobs::run("", Show { owner: HWND2(self.window.get()), quiet: true, items, progress: Some(progress), ..Show::default() }, f, move |r| {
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
    fn message(&self, h: HWND, m: u32, w: usize, l: isize) -> Option<isize> {
        match m {
            WM_SIZE => self.layout(),
            WM_COMMAND if w & 0xffff == IDCANCEL as usize => self.close(),
            WM_COMMAND if w & 0xffff == IDOK as usize => self.open_row(),
            WM_COMMAND if (w & 0xffff).checked_sub(100).is_some_and(|i| i < self.buttons.len()) => self.press((w & 0xffff) - 100),
            WM_CLOSE => {
                if let Some(j) = self.job.take() {
                    j.cancel();
                }
                OPEN.with_borrow_mut(|o| o.retain(|x| x.window.get() != h));
                unsafe {
                    SetForegroundWindow(app().window.get());
                    DestroyWindow(h);
                }
            }
            WM_NOTIFY => {
                // SAFETY: only the list sends these codes.
                unsafe {
                    let n = &*(l as *const NMHDR);
                    if n.hwndFrom != self.list.get() {
                        return None;
                    }
                    match n.code {
                        LVN_GETDISPINFOW => {
                            let i = &mut (*(l as *mut NMLVDISPINFOW)).item;
                            if i.mask & LVIF_TEXT != 0 {
                                let t = self.rows.borrow().get(i.iItem as usize).and_then(|r| r.get(i.iSubItem as usize).cloned());
                                fill(i, &t.unwrap_or_default());
                            }
                        }
                        NM_DBLCLK => self.open_row(),
                        NM_CUSTOMDRAW if self.bars.get().is_some() || !self.odd.borrow().is_empty() => return Some(self.draw(&mut *(l as *mut NMLVCUSTOMDRAW))),
                        _ => return None,
                    }
                }
            }
            _ => return None,
        }
        Some(0)
    }
    fn draw(&self, d: &mut NMLVCUSTOMDRAW) -> isize {
        match d.nmcd.dwDrawStage {
            CDDS_PREPAINT => return CDRF_NOTIFYITEMDRAW as isize,
            CDDS_ITEMPREPAINT if self.odd.borrow().contains(&d.nmcd.dwItemSpec) => {
                d.clrText = rgb(180, 30, 30);
                return CDRF_NEWFONT as isize;
            }
            CDDS_ITEMPREPAINT => return CDRF_NOTIFYSUBITEMDRAW as isize,
            s if s == CDDS_ITEMPREPAINT | CDDS_SUBITEM && Some(d.iSubItem) == self.bars.get() => {}
            _ => return CDRF_DODEFAULT as isize,
        }
        let t = self.rows.borrow().get(d.nmcd.dwItemSpec).and_then(|r| r.get(d.iSubItem as usize).cloned()).unwrap_or_default();
        let share: i32 = t.trim_end_matches([' ', '%']).parse().unwrap_or(0);
        let h = self.window.get();
        let mut r = RECT { top: d.iSubItem, left: LVIR_BOUNDS as i32, ..RECT::default() };
        send(self.list.get(), LVM_GETSUBITEMRECT, d.nmcd.dwItemSpec, &raw mut r as isize);
        let (left, right) = (r.left + px(h, 8), r.right - px(h, 52));
        let (top, bottom) = (r.top + px(h, 5), r.bottom - px(h, 5));
        // SAFETY: Windows lends the drawing context for this call.
        unsafe {
            for (to, colour) in [(right, rgb(232, 236, 241)), (left + (right - left) * share.clamp(0, 100) / 100, rgb(45, 125, 210))] {
                let b = CreateSolidBrush(colour);
                FillRect(d.nmcd.hdc, &RECT { left, top, right: to, bottom }, b);
                DeleteObject(b as HGDIOBJ);
            }
            SetBkMode(d.nmcd.hdc, TRANSPARENT as i32);
            let s = w(&t);
            let mut q = RECT { left: right, right: r.right - px(h, 8), ..r };
            DrawTextW(d.nmcd.hdc, s.as_ptr(), -1, &mut q, DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        }
        CDRF_SKIPDEFAULT as isize
    }
    fn open_row(&self) {
        let (me, f) = (self.me.borrow().upgrade(), self.open.clone());
        if !self.selected().is_empty() {
            me.inspect(|m| f(m));
        }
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
    unsafe { SetForegroundWindow(a.window.get()) };
    a.activate(a.side.get());
}
/// Show an item in the active panel.
fn reveal(p: &Path) {
    let a = app();
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned());
    a.panel().go(folder(p.parent().unwrap_or(p)), name);
    unsafe { SetForegroundWindow(a.window.get()) };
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
        text("Look in:", root.display().to_string()), text("Names:", "*.*"), text("Containing text:", ""), check("The text is a regular expression", false), check("Match upper and lower case", false),
        check("Look into hidden folders", settings::with(|s| s.show_hidden)), check("Look at names inside archives", false), text("At least (KB):", ""), text("At most (KB):", ""), text("Changed in the last (days):", ""),
    ];
    let Some(a) = form::ask(app().window.get(), "Find Files", "", f, &["Find", "Cancel"]) else { return };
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
            Err(e) => tell(x.window.get(), "The results could not be listed", &e.to_string()),
        }
    });
    let x = ListWindow::new("Find Files", &[("Name", 220, false), ("Folder", 380, false), ("Size", 80, true), ("Date modified", 130, false), ("Text", 260, false)], vec![
        ("View", act(|x| if let Some(i) = x.selected().first() { viewer::show(&row_path(x, *i)) })), ("Go to File", reveal_row()), ("List All in Panel", list),
    ], reveal_row());
    enable(x.buttons[2].0, false);
    let y = x.clone();
    let items = Rc::new(move |v: serde_json::Value| {
        let hits: Vec<Hit> = serde_json::from_value(v).unwrap_or_default();
        let mut f = found.borrow_mut();
        for h in &hits {
            if h.inner.is_some() { f.1 += 1 } else { f.0.push(h.path.clone().into()) }
        }
        enable(y.buttons[2].0, !f.0.is_empty());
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
        let h = x.window.get();
        // Never every copy of something at once.
        let g = s.borrow().clone();
        if sel.iter().any(|i| (0..g.len()).filter(|k| g[*k] == g[*i]).all(|k| sel.contains(&k))) {
            return tell(h, "Keep at least one copy", "All copies of a file are selected. Leave out the one you want to keep.");
        }
        let paths: Vec<_> = sel.iter().map(|i| row_path(x, *i)).collect();
        if confirm(h, &t!("Move {} to the Recycle Bin?", count(paths.len() as u64, "file")), "At least one copy of each file stays.", "Move to Recycle Bin") {
            let (x, s) = (x.clone(), s.clone());
            app().job("Recycle duplicates", move |c| ops::delete(c, &paths, false, &Options::default()), move |r| {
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
    let x = ListWindow::new(&t!("Duplicates in “{}”", name_of(&folder(&root))), &[("Name", 240, false), ("Folder", 420, false), ("Size", 90, true), ("Group", 60, true)], vec![("Move to Recycle Bin…", recycle), ("Go to File", reveal_row())], reveal_row());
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
        let mut v: Vec<_> = u.items.iter().map(|i| vec![format!("{}{}", i.name, if i.dir { "\\" } else { "" }), bytes(i.size), share(i.size), i.files.to_string()]).collect();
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
    let Some(a) = form::ask(app().window.get(), "Compare and Synchronise", &message, f, &["Compare", "Cancel"]) else { return };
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
            vec![s.pair.rel.replace('/', "\\"), side(&s.pair.left), c.into(), side(&s.pair.right)]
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
        let h = x.window.get();
        if v.is_empty() {
            return tell(h, "There is nothing to do", "The folders match, or every item is skipped.");
        }
        let m = t!("{} will be copied, replacing older versions.\n{} will go to the Recycle Bin.", count(copies, "item"), count(deletes, "item"));
        if confirm(h, "Synchronise the folders?", &m, "Synchronise") {
            let (l, r, x) = (l.clone(), r.clone(), x.clone());
            app().job("Synchronise", move |c| cmp::synchronise(c, &l, &r, &v, false), move |r| {
                x.close();
                finished("Not everything was synchronised", r);
            });
        }
    });
    let x = ListWindow::new("Compare and Synchronise", &[("Item", 330, false), ("Left", 210, false), ("Change", 100, false), ("Right", 210, false)], vec![("Skip Selected", skip), ("Synchronise…", go)], nothing());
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
    let Some(a) = form::ask(app().window.get(), &t!("Rename {}", count(paths.len() as u64, "item")), help, f, &["Preview", "Cancel"]) else { return };
    let values = |a: &Answer| (0..9).map(|i| a.text(i).to_string()).collect::<Vec<_>>();
    let r = rule(&values(&a));
    let v = match core::preview_rename(&paths, &r) {
        Ok(v) => v,
        Err(e) => return tell(app().window.get(), "The rule is not valid", &e.to_string()),
    };
    let bad = v.iter().filter(|x| x.error.is_some()).count();
    let (p, q) = (paths.clone(), r.clone());
    let again = act(move |x| {
        x.close();
        batch_rename(p.clone(), q.clone());
    });
    let pairs: Vec<_> = v.iter().filter(|r| r.old != r.new).map(|r| (PathBuf::from(&r.path), Path::new(&r.path).with_file_name(&r.new))).collect();
    let go = act(move |x| {
        match core::batch_rename(&paths, &r) {
            Ok(_) => x.close(),
            Err(e) => app().refused(x.window.get(), "Nothing was renamed", &e, &[Task::RenameAll { pairs: pairs.clone() }]),
        }
        app().refresh();
    });
    let x = ListWindow::new("Rename Preview", &[("Old name", 300, false), ("New name", 300, false), ("Problem", 200, false)], vec![("Change Rule…", again), ("Rename", go)], nothing());
    x.set(v.into_iter().map(|r| vec![r.old, r.new, r.error.unwrap_or_default()]).collect());
    x.note(&if bad > 0 { t!("{} cannot be renamed like this.", count(bad as u64, "item")) } else { t!("Nothing has been renamed yet.") });
    enable(x.buttons[1].0, bad == 0);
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
    let Some(a) = form::ask(app().window.get(), "Checksums", "", vec![choice("Type:", &kinds.map(|k| k.0), 0)], &["Calculate", "Cancel"]) else { return };
    let (_, algorithm, ext) = kinds[a.at(0)];
    let base = app().panel().at().path;
    let lines = move |x: &ListWindow| -> String {
        x.rows.borrow().iter().filter(|r| !r[2].is_empty()).map(|r| {
            let p = Path::new(&r[1]).join(&r[0]);
            let name = p.strip_prefix(&base).unwrap_or(&p).display().to_string().replace('\\', "/");
            if ext == "sfv" { format!("{name} {}\n", r[2]) } else { format!("{} *{name}\n", r[2]) }
        }).collect()
    };
    let (l, dir) = (lines.clone(), app().panel().at().path);
    let copy = act(move |x| set_clipboard(13, &w(&l(x).replace('\n', "\r\n")).iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<_>>()));
    let save = act(move |x| {
        let h = x.window.get();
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
        addons::edit(x.window.get(), None, false);
        fill(x);
    });
    let edit = act(move |x| if let Some(a) = chosen(x).first() {
        addons::edit(x.window.get(), Some(a.clone()), false);
        fill(x);
    });
    let turn = act(move |x| if let Some(a) = chosen(x).first() {
        addons::toggle(x.window.get(), a);
        fill(x);
    });
    let remove = act(move |x| {
        addons::remove(x.window.get(), &chosen(x));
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
            app().undo(x.window.get(), &e, move || if OPEN.with_borrow(|o| o.iter().any(|x| Rc::ptr_eq(x, &y))) { f(&y) });
        }
        Some(_) => tell(x.window.get(), "This cannot be undone", ""),
        None => tell(x.window.get(), "Select an operation to see more about it.", ""),
    });
    let (l, f) = (list.clone(), fill.clone());
    let go_on = act(move |x| match chosen(&l, x) {
        Some(e) if e.can_continue => {
            let (f, y) = (f.clone(), x.clone());
            app().resume(&e, move || if OPEN.with_borrow(|o| o.iter().any(|x| Rc::ptr_eq(x, &y))) { f(&y) });
        }
        Some(_) => tell(x.window.get(), "This operation cannot be continued", ""),
        None => tell(x.window.get(), "Select an operation to see more about it.", ""),
    });
    let f = fill.clone();
    let clear = act(move |x| {
        if confirm(x.window.get(), "Clear the history?", "Your files stay as they are, but nothing done so far can be undone any more. Replaced files that were kept are deleted.", "Clear") {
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
        tell(x.window.get(), &e.title, &v.join("\n"));
    });
    let x = ListWindow::new("Operation History", &[("Time", 130, false), ("Operation", 420, false), ("Result", 240, false)], vec![("Clear History…", clear), ("Continue", go_on), ("Undo…", undo)], more);
    fill(&x);
}
pub fn shortcuts() {
    let own = settings::with(|s| s.shortcuts.clone());
    let change = act(|_| {
        // The file exists once something has been saved.
        app().save();
        let f = settings::file();
        shell("open", &crate::app::system_program("notepad.exe"), &format!("\"{}\"", f.display()), f.parent().unwrap_or(&home()));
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
