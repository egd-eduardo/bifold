//! The person's own commands: adding and changing them, and what they wrote.

use crate::app::{Work, app};
use crate::command::{ALL, Command, Key};
use crate::form::{self, Field, Owner, check, confirm, tell, text};
use crate::panel::{folder, name_of};
use crate::settings::{self, Settings};
use bifold_core::addons::{self, Addon, Outcome};
use bifold_core::error::Result;
use bifold_core::i18n::tr;
use bifold_core::t;
use std::cell::RefCell;

/// What a button, a key or a line in a menu does: a command of Bifold, or one
/// of the person's own.
#[derive(Debug, Clone, PartialEq)]
pub enum Button {
    Do(Command),
    Own(Addon),
}
impl Button {
    pub fn named(s: &str) -> Option<Button> {
        Command::named(s).map(Button::Do).or_else(|| settings::with(|x| x.addons.iter().find(|a| a.id == s).cloned()).map(Button::Own))
    }
    pub fn id(&self) -> &str {
        match self {
            Button::Do(c) => c.name(),
            Button::Own(a) => &a.id,
        }
    }
    pub fn title(&self) -> &str {
        match self {
            Button::Do(c) => c.title().trim_end_matches('…'),
            Button::Own(a) => &a.name,
        }
    }
    pub fn explanation(&self) -> String {
        match self {
            Button::Do(c) => c.explanation().into(),
            Button::Own(a) if a.on => addons::about(a).runs,
            Button::Own(_) => tr("Switched off").into(),
        }
    }
    /// The first of its keys, as people read it.
    pub fn key(&self) -> String {
        let k = match self {
            Button::Do(c) => settings::with(|s| c.keys(&s.shortcuts).first().copied()),
            Button::Own(a) => Key::parse(&a.key),
        };
        k.map(|k| k.display()).unwrap_or_default()
    }
    pub fn tip(&self) -> String {
        let k = Some(self.key()).filter(|k| !k.is_empty()).map(|k| format!("  ({k})")).unwrap_or_default();
        format!("{}{k}{}{}", self.title(), if cfg!(windows) { "\r\n" } else { "\n" }, self.explanation())
    }
    /// The name of its picture, and the letter to put on it.
    pub fn picture(&self) -> (String, String) {
        match self {
            Button::Do(c) => (c.name().into(), String::new()),
            Button::Own(a) => {
                let (n, letter) = addons::tile(a);
                (format!("tile{n}"), letter)
            }
        }
    }
}

/// A line of the command palette.
pub struct Entry {
    id: String,
    pub title: String,
    pub detail: String,
    pub picture: (String, String),
    does: Does,
}
enum Does {
    Press(Button),
    Workspace(String),
    Go(String),
}
// Used lately, for as long as Bifold is open
thread_local! { static RECENT: RefCell<Vec<String>> = RefCell::default(); }
/// Everything that can be done now, what was used lately first.
pub fn entries() -> Vec<Entry> {
    let a = app();
    let press = |b: Button| Entry {
        id: b.id().into(), title: b.title().into(), detail: Some(b.key()).filter(|k| !k.is_empty() || matches!(b, Button::Do(_))).unwrap_or_else(|| t!("Own command")), picture: b.picture(), does: Does::Press(b),
    };
    let mut v: Vec<_> = ALL.iter().filter(|c| **c != Command::Palette && a.state(**c).0).map(|c| press(Button::Do(*c))).collect();
    let (own, places, favourites) = settings::with(|s| (s.addons.clone(), s.workspaces.iter().map(|w| w.name.clone()).collect::<Vec<_>>(), s.favourites.clone()));
    v.extend(own.into_iter().filter(|a| a.on).map(|a| press(Button::Own(a))));
    let other = |c: Command, title: String, kind: &'static str, does| Entry { id: format!("{kind}:{title}"), title, detail: tr(kind).into(), picture: (c.name().into(), String::new()), does };
    v.extend(places.into_iter().map(|w| other(Command::Workspaces, w.clone(), "Workspace", Does::Workspace(w))));
    v.extend(favourites.into_iter().map(|f| other(Command::AddFavourite, name_of(&folder(&f)), "Favourite", Does::Go(f))));
    let recent = RECENT.with_borrow(Clone::clone);
    v.sort_by_key(|e| recent.iter().position(|r| *r == e.id).unwrap_or(usize::MAX));
    v
}
pub fn choose(e: &Entry) {
    RECENT.with_borrow_mut(|r| {
        r.retain(|x| *x != e.id);
        r.insert(0, e.id.clone());
        r.truncate(8);
    });
    let a = app();
    match &e.does {
        Does::Press(b) => a.press(b),
        Does::Workspace(w) => a.workspace(&Work::Open(w.clone())),
        Does::Go(f) => a.panel().go(folder(f), None),
    }
}

impl Settings {
    fn drop_buttons(&mut self, id: &str) {
        self.toolbar.retain(|b| b != id);
        self.centre.retain(|b| b != id);
    }
}

/// The keys typed as text, and why they cannot be used.
fn keys(typed: &str, id: &str) -> Option<String> {
    if typed.is_empty() {
        return None;
    }
    let Some(k) = Key::parse(typed) else { return Some(t!("“{}” is not a key. Write it like ctrl+shift+1 or f12", typed)) };
    if !k.ctrl && !k.alt && !k.is_function() {
        return Some(t!("Use Ctrl or Alt, or a function key. Other keys jump to names."));
    }
    let owner = settings::with(|s| {
        let own = ALL.iter().find(|c| c.keys(&s.shortcuts).contains(&k)).map(|c| c.title().trim_end_matches('…').to_string());
        own.or_else(|| s.addons.iter().find(|a| a.id != id && Key::parse(&a.key) == Some(k)).map(|a| a.name.clone()))
    });
    owner.map(|o| t!("{} already belongs to “{}”", k.display(), o))
}
/// Add a command, or change one. A new button goes into the bar whose menu asked.
pub fn edit(h: Owner, old: Option<Addon>, upright: bool) {
    let new = old.is_none();
    let mut a = old.unwrap_or_else(|| Addon { arguments: "%F".into(), on: true, ..Addon::default() });
    let mut button = new || settings::with(|s| s.toolbar.contains(&a.id) || s.centre.contains(&a.id));
    let mut wrong = None::<String>;
    loop {
        let note = [
            wrong.take().map(|w| format!("⚠  {w}")), Some(t!("It runs with your rights, on what you select, when you ask for it. Bifold cannot undo what it does.")),
            Some(t!("%F all selected files · %1 one file at a time · %N its name · %B name without extension · %P this folder · %O the other panel’s folder")),
        ].into_iter().flatten().collect::<Vec<_>>().join("\n\n");
        let f = vec![
            text("Name:", &a.name), Field::Program { label: tr("Program:"), value: a.program.clone() }, text("Arguments:", &a.arguments), text("Keys:", &a.key),
            check("Show that it is running, and what it wrote", a.output), check("Button in the toolbar", button),
        ];
        let Some(x) = form::ask(h, if new { "Add a Command" } else { "Edit Command" }, &note, f, &["Save", "Cancel"]) else { return };
        (a.name, a.program, a.arguments, a.output, button) = (x.text(0).trim().into(), x.text(1).trim().into(), x.text(2).into(), x.on(4), x.on(5));
        a.key = x.text(3).to_lowercase().split_whitespace().collect();
        wrong = addons::about(&a).problem.or_else(|| keys(&a.key, &a.id));
        if wrong.is_none() {
            break;
        }
    }
    if new {
        a.id = addons::new_id();
    }
    settings::update(|s| {
        let there = s.toolbar.contains(&a.id) || s.centre.contains(&a.id);
        if button && !there {
            if upright { &mut s.centre } else { &mut s.toolbar }.push(a.id.clone());
        } else if !button {
            s.drop_buttons(&a.id);
        }
        match s.addons.iter_mut().find(|x| x.id == a.id) {
            Some(x) => *x = a,
            None => s.addons.push(a),
        }
    });
    app().own_changed();
}
/// Switching off needs no question. Switching on shows what will run.
pub fn toggle(h: Owner, a: &Addon) {
    if !a.on {
        let x = addons::about(a);
        if let Some(p) = x.problem {
            return tell(h, &t!("“{}” cannot be switched on", a.name), &p);
        }
        let what = format!("{}\n\n{}\n\n{}", tr("It starts this program with your rights:"), x.runs, t!("It receives: {}", x.receives));
        if !confirm(h, &t!("Switch on “{}”?", a.name), &what, "Switch On") {
            return;
        }
    }
    settings::update(|s| if let Some(x) = s.addons.iter_mut().find(|x| x.id == a.id) { x.on = !a.on });
    app().own_changed();
}
pub fn remove(h: Owner, gone: &[Addon]) {
    let [first, ..] = gone else { return };
    let title = if gone.len() == 1 { t!("Remove “{}”?", first.name) } else { t!("Remove {}?", crate::format::count(gone.len() as u64, "command")) };
    if confirm(h, &title, "Its button and keys go too. The program itself stays on this computer.", "Remove") {
        settings::update(|s| for a in gone {
            s.drop_buttons(&a.id);
            s.addons.retain(|x| x.id != a.id);
        });
        app().own_changed();
    }
}
/// Failure is always reported; what it wrote only if that was asked for.
pub fn finished(h: Owner, a: &Addon, r: Result<Outcome>) {
    let o = match r {
        Ok(o) => o,
        Err(e) if e.is_cancelled() => return,
        Err(e) => return tell(h, &t!("“{}” did not succeed", a.name), &e.to_string()),
    };
    let wrote = o.output.trim_matches('\n');
    if o.failed.is_none() && (!a.output || wrote.is_empty()) {
        return;
    }
    let title = if o.failed.is_some() { t!("“{}” did not succeed", a.name) } else { t!("“{}” has finished", a.name) };
    let f = if wrote.is_empty() { vec![] } else { vec![Field::Report(wrote.into())] };
    form::ask(h, &title, o.failed.as_deref().unwrap_or(""), f, &["OK"]);
}
