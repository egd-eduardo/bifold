//! Two questions behind Settings: the font and colours of the lists, and where
//! the settings are kept.

use crate::app::app;
use crate::command::Command;
use crate::form::{self, Field, Form, choice, confirm, tell};
use crate::{jobs, settings};
use bifold_core::error::Error;
use bifold_core::i18n::tr;
use bifold_core::look::{Colours, Look, OWN, SCHEMES, SIZES};
use bifold_core::place::Choice;
use bifold_core::{store, t, update};
use std::path::{Path, PathBuf};

#[cfg(windows)]
macro_rules! here { () => { app().window.get() } }
#[cfg(not(windows))]
macro_rules! here { () => { &app().window } }

// ---------------------------------------------------------------- font and colours

/// Fields 0 to 2 are choices, 3 to 7 the colours.
const COLOURS: usize = 3;
fn list(c: Colours) -> [String; 5] {
    [c.text, c.back, c.band, c.marked, c.cursor]
}
fn scheme(at: usize) -> &'static str {
    match at.checked_sub(1) {
        None => "",
        Some(i) => SCHEMES.get(i).map_or(OWN, |s| s.name),
    }
}
/// The colours of a scheme appear as soon as it is chosen.
fn follow(f: &Form, field: usize) {
    let name = scheme(f.value(0).parse().unwrap_or(0));
    if field == 0 && name != OWN {
        for (i, c) in list(Look { scheme: name.into(), ..Look::default() }.offered()).iter().enumerate() {
            f.set(COLOURS + i, c);
        }
    }
}
fn wear(l: &Look) {
    settings::change(|s| s.look = l.clone());
    app().dress();
}
pub fn fonts() {
    let before = settings::with(|s| s.look.clone());
    let mut look = before.clone();
    let families = app().families();
    let sizes: Vec<u32> = SIZES.collect();
    loop {
        let schemes = [t!("Like the system")].into_iter().chain(SCHEMES.iter().map(|s| tr(s.title).into())).chain([t!("My own colours")]).collect();
        let at = if look.scheme == OWN { SCHEMES.len() + 1 } else { SCHEMES.iter().position(|s| s.name == look.scheme).map_or(0, |i| i + 1) };
        let mut f = vec![
            Field::Choice { label: tr("Colours:"), items: schemes, at },
            Field::Choice { label: tr("Font:"), items: [t!("The system’s font")].into_iter().chain(families.iter().cloned()).collect(), at: families.iter().position(|f| *f == look.font).map_or(0, |i| i + 1) },
            Field::Choice { label: tr("Text size:"), items: [t!("Like the system")].into_iter().chain(sizes.iter().map(|n| format!("{n} pt"))).collect(), at: sizes.iter().position(|n| Some(*n) == look.points()).map_or(0, |i| i + 1) },
        ];
        let labels = [tr("Text:"), tr("Background:"), tr("Every other row:"), tr("Selected files:"), tr("Cursor:")];
        f.extend(labels.into_iter().zip(list(look.offered())).map(|(label, value)| Field::Colour { label, value }));
        let a = form::ask_and_follow(here!(), "Fonts and Colours", "For the lists of files, the preview pane and the viewer. If you change a colour, the scheme becomes your own.", f, &["Save", "Try", "Cancel"], Some(Box::new(follow)));
        let Some(a) = a else { return wear(&before) };
        let c = |i: usize| a.text(COLOURS + i).trim().to_string();
        let mut new = look.answered(scheme(a.at(0)), Colours { text: c(0), back: c(1), band: c(2), marked: c(3), cursor: c(4) });
        new.font = a.at(1).checked_sub(1).map(|i| families[i].clone()).unwrap_or_default();
        new.size = a.at(2).checked_sub(1).map_or(0, |i| sizes[i]);
        look = new;
        if !look.valid() {
            tell(here!(), "This is not a colour", "Write a colour as # and six digits, such as #0a1a3c, or choose one.");
            continue;
        }
        wear(&look);
        if a.button > 0 || look.hard_to_read() && !confirm(here!(), "These colours are hard to read", "The text is almost the colour of its background.", "Keep Them") {
            continue;
        }
        return settings::update(|_| {});
    }
}

// ---------------------------------------------------------------- where they are kept

/// When Bifold opens: somebody has taken the stick out.
pub fn look_for_the_folder() {
    if let Some(p) = settings::missing() {
        tell(here!(), "The folder with your settings is not there", &t!("{}\n\nUntil it is back, Bifold uses the settings in\n{}", p.display(), settings::file().display()));
    }
}
fn same(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}
pub fn place() {
    let homes = settings::homes();
    let mut now = homes.choice();
    loop {
        let at = match now { Choice::User => 0, Choice::Program => 1, Choice::Folder(_) => 2 };
        let other = if let Choice::Folder(p) = &now { p.display().to_string() } else { String::new() };
        let f = vec![choice("Keep settings:", &["In your user folder", "Beside the program", "In another folder"], at), Field::Folder { label: tr("Other folder:"), value: other }];
        let note = t!("They are now in\n{}\n\nOn a USB stick, keep them beside the program or in a folder on the stick, and they travel with it. Connections to servers and the history for undoing do not move with them.", settings::file().display());
        let Some(a) = form::ask(here!(), "Where Settings Are Kept", &note, f, &["Save", "Export…", "Import…", "Cancel"]) else { return };
        match a.button {
            1 => return export(),
            2 => return import(),
            _ => {}
        }
        now = match a.at(0) { 0 => Choice::User, 1 => Choice::Program, _ => Choice::Folder(a.text(1).trim().trim_matches('"').into()) };
        let r = homes.try_out(&now).and_then(|to| go(&now, to));
        match r {
            Ok(()) => return,
            Err(e) => tell(here!(), "The settings stay where they are", &e.to_string()),
        }
    }
}
fn go(c: &Choice, to: PathBuf) -> Result<(), Error> {
    let homes = settings::homes();
    app().save();
    if same(&to, &settings::file()) {
        return homes.choose(c);
    }
    if to.exists() {
        let a = form::ask(here!(), "There are settings in this folder already", &t!("{}\n\nBifold can use those and open again, or replace them with the present ones.", to.display()), vec![], &["Use Those", "Replace", "Cancel"]);
        match a.map(|a| a.button) {
            Some(0) => {
                if still_busy() {
                    return Ok(());
                }
                homes.choose(c)?;
                return again();
            }
            Some(_) => {}
            None => return Ok(()),
        }
    }
    settings::write_to(&to)?;
    homes.choose(c)?;
    let old = settings::file();
    settings::move_to(to.clone());
    tell(here!(), "The settings have moved", &t!("From now on they are in\n{}\n\nThe old file stays as it was:\n{}", to.display(), old.display()));
    Ok(())
}
fn still_busy() -> bool {
    if jobs::busy() {
        tell(here!(), "Other work is still running", "Choose this again when it has finished.");
    }
    jobs::busy()
}
/// Close without saving, and open again with what is in the file now.
fn again() -> Result<(), Error> {
    settings::close();
    if form::SCRIPT.with_borrow(|s| s.is_some()) {
        return Ok(());
    }
    update::reopen(&std::env::current_exe()?)?;
    app().run(Command::Quit);
    Ok(())
}
fn export() {
    app().save();
    form::choose_new_file(here!(), "Bifold Settings.json", |p| {
        if let Err(e) = settings::write_to(&p) {
            tell(here!(), "The settings were not exported", &e.to_string());
        }
    });
}
fn import() {
    form::choose_json(here!(), |p| read(&p));
}
pub fn read(p: &Path) {
    let r = store::import(p).map(|v| store::merge::<settings::Settings>(&v));
    let r = r.and_then(|mut s| {
        let usual = settings::Settings::default();
        let programs: Vec<_> = [(&s.editor, &usual.editor), (&s.viewer, &usual.viewer)].into_iter().filter(|(a, b)| a != b).map(|(a, _)| format!("• {a}")).collect();
        let mut what = vec![t!("They replace the present ones, and Bifold opens again.")];
        if !s.addons.is_empty() {
            what.push(t!("Its add-ons are switched off. Look at them before you switch them on."));
        }
        if !confirm(here!(), "Import these settings?", &what.join("\n\n"), "Import") || still_busy() {
            return Ok(());
        }
        // The file may come from somebody else, and these would run on F3 and F4.
        if !programs.is_empty() && form::ask(here!(), "Use the programs from this file?", &format!("{}\n{}", tr("They start when you view or edit files:"), programs.join("\n")), vec![], &["Leave Them Out", "Use Them"]).is_none_or(|a| a.button == 0) {
            (s.editor, s.viewer) = (usual.editor, usual.viewer);
        }
        app().save();
        let v = serde_json::to_value(&s).map_err(|e| Error::invalid(e.to_string()))?;
        store::save(&settings::file(), &v)?;
        again()
    });
    if let Err(e) = r {
        tell(here!(), "The settings were not imported", &e.to_string());
    }
}
