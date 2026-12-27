//! Newer versions of Bifold: the questions about them, and what follows.
//! The engine finds, checks and installs them.

use crate::app::{app, browse};
use crate::command::Command;
use crate::form::{self, tell};
use crate::format::bytes;
use crate::jobs::{self, Show};
use crate::settings;
use bifold_core::t;
use bifold_core::update::{self, Source, Update, Way};
use std::cell::RefCell;
use std::path::PathBuf;

const DAY: u64 = 24 * 60 * 60;

/// This program, and where newer ones come from. Tests put others here.
#[derive(Clone)]
pub struct Me {
    pub exe: PathBuf,
    pub version: String,
    pub from: Source,
}
thread_local! {
    // Asked early: once the file has been replaced, Linux gives another answer.
    static ME: RefCell<Me> = RefCell::new(Me { exe: std::env::current_exe().unwrap_or_default(), version: update::VERSION.into(), from: Source::default() });
}
fn me() -> Me {
    ME.with_borrow(Clone::clone)
}
#[cfg(windows)]
macro_rules! here { () => { app().window.get() } }
#[cfg(not(windows))]
macro_rules! here { () => { &app().window } }

fn place() -> PathBuf {
    settings::file().with_file_name("updates")
}
fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// When Bifold opens. Whoever has just met it is not asked yet.
pub fn start(first_time: bool) {
    update::started(&me().exe, &place());
    if first_time {
        return;
    }
    if settings::with(|s| s.updates.is_empty()) {
        ask();
    }
    // A clock that was wrong for a while must not put it off for years.
    if settings::with(|s| s.updates == "daily" && !(now()..now() + 8 * DAY).contains(&s.next_look)) {
        look(false);
    }
}
/// Once. The answer can be changed in Settings.
pub fn ask() {
    let a = form::ask(here!(), "Look for new versions?", "Bifold can look on GitHub once a day, when it opens. GitHub sees the address of your internet connection, as every website does. Bifold sends nothing about you or your files, and installs nothing without asking.\n\nYou can change this in Settings, or look yourself with “Check for Updates”.", vec![], &["Look Daily", "Do Not Look"]);
    settings::update(|s| s.updates = if a.is_some_and(|a| a.button == 0) { "daily" } else { "never" }.into());
}
/// `asked`: somebody waits for the answer. Otherwise only good news is told.
pub fn look(asked: bool) {
    let m = me();
    let how = if asked { Show::over(here!()) } else { Show::quietly(here!()) };
    let version = m.version.clone();
    jobs::run("Check for updates", how, move |c| update::check(c, &m.from, &m.version, &m.exe), move |r| {
        if r.is_ok() {
            settings::update(|s| s.next_look = now() + DAY);
        }
        match r {
            // Never on top of another question
            Ok(Some(u)) if asked || !form::asking() => offer(u),
            Ok(None) if asked => tell(here!(), &t!("Bifold {} is the newest version", version), ""),
            Err(e) if asked && !e.is_cancelled() => tell(here!(), "Bifold could not look for a new version", &e.to_string()),
            _ => {}
        }
    });
}
pub fn offer(u: Update) {
    let has = t!("You have version {}.", me().version);
    let what = match u.way {
        Way::ByHand => t!("This copy cannot replace itself. The new version is on GitHub."),
        Way::Package => t!("Bifold downloads {} and checks that it comes from the author. Your system then installs it, and may ask for your password.", bytes(u.size)),
        _ => t!("Bifold downloads {} and checks that it comes from the author. Then it closes, and opens again as the new version. Your tabs and settings stay.", bytes(u.size)),
    };
    let buttons: &[&str] = if u.way == Way::ByHand { &["Open GitHub", "Not Now"] } else { &["Update", "What Is New", "Not Now"] };
    let a = form::ask(here!(), &t!("Bifold {} is available", u.version), &format!("{has}\n\n{what}"), vec![], buttons).map(|a| a.button);
    match a {
        Some(0) if u.way == Way::ByHand => browse(update::PAGE),
        Some(0) => fetch(u),
        Some(1) if u.way != Way::ByHand => {
            browse(update::PAGE);
            offer(u);
        }
        // Not every day again
        _ => settings::update(|s| s.next_look = now() + 7 * DAY),
    }
}
fn fetch(u: Update) {
    let (m, v) = (me(), u.clone());
    jobs::run(&t!("Download Bifold {}", u.version), Show::over(here!()), move |c| update::fetch(c, &m.from, &v, &place()), move |r| match r {
        Ok(file) => install(u, file),
        Err(e) => failed(e),
    });
}
fn failed(e: bifold_core::Error) {
    if !e.is_cancelled() {
        tell(here!(), "Bifold was not updated", &e.to_string());
    }
}
fn install(u: Update, file: PathBuf) {
    #[cfg(target_os = "linux")]
    if u.way == Way::Package {
        return hand_over(&file);
    }
    if jobs::busy() {
        return tell(here!(), "Other work is still running", "The new version is downloaded. When the work has finished, choose “Check for Updates” again to install it.");
    }
    let m = me();
    let exe = m.exe.clone();
    let setup = u.way == Way::Setup;
    jobs::run(&t!("Install Bifold {}", u.version), Show::over(here!()), move |c| update::install(c, &u, &file, &m.exe), move |r| {
        // The installer opens Bifold by itself.
        match r.and_then(|()| if setup { Ok(()) } else { update::reopen(&exe) }) {
            Ok(()) => app().run(Command::Quit),
            Err(e) => failed(e),
        }
    });
}
#[cfg(target_os = "linux")]
/// A package belongs to the system, which has its own way to ask for permission.
fn hand_over(file: &std::path::Path) {
    let command = format!("sudo apt install '{}'", file.display().to_string().replace('\'', r"'\''"));
    let what = t!("Your system can install it now. If nothing opens, type this in a terminal:\n\n{}\n\nThen close Bifold and open it again.", command);
    match form::ask(here!(), "The new version is downloaded and checked", &what, vec![], &["Install", "Copy Command", "Not Now"]).map(|a| a.button) {
        Some(0) => crate::app::open_file(file),
        Some(1) => crate::app::set_clipboard(&command),
        _ => {}
    }
}
/// For tests
pub fn pretend(m: Me) {
    ME.set(m);
}
