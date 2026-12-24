#![cfg_attr(windows, windows_subsystem = "windows")]
#![allow(clippy::too_many_arguments, clippy::type_complexity)]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod bar;
#[cfg(windows)]
mod command;
#[cfg(windows)]
mod form;
#[cfg(windows)]
mod format;
#[cfg(windows)]
mod jobs;
#[cfg(windows)]
mod panel;
#[cfg(windows)]
mod selftest;
#[cfg(windows)]
mod settings;
#[cfg(windows)]
mod tools;
#[cfg(windows)]
mod viewer;
#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    win::start();
    jobs::start();
    if first.as_deref() == Some("--self-test".as_ref()) {
        std::process::exit(selftest::run(args.next().map(Into::into)));
    }
    settings::load();
    app::start();
    if let Some(p) = first {
        app::app().panel().typed(&p.to_string_lossy());
    }
    while win::step() {}
}
#[cfg(not(windows))]
fn main() {
    eprintln!("This front end is for Windows. On a Mac, use scripts/package-macos.sh.");
}
