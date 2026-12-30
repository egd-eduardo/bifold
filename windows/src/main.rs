#![cfg_attr(windows, windows_subsystem = "windows")]
#![allow(clippy::too_many_arguments, clippy::type_complexity)]

#[cfg(windows)]
mod addons;
#[cfg(windows)]
mod app;
#[cfg(windows)]
mod bar;
#[cfg(windows)]
mod choices;
#[cfg(windows)]
mod command;
#[cfg(windows)]
mod form;
#[cfg(windows)]
mod format;
#[cfg(windows)]
mod help;
#[cfg(windows)]
mod jobs;
#[cfg(windows)]
mod palette;
#[cfg(windows)]
mod panel;
#[cfg(windows)]
mod peek;
#[cfg(windows)]
mod preview;
#[cfg(windows)]
mod secret;
#[cfg(windows)]
mod selftest;
#[cfg(windows)]
mod servers;
#[cfg(windows)]
mod settings;
#[cfg(windows)]
mod tools;
#[cfg(windows)]
mod updates;
#[cfg(windows)]
mod viewer;
#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() {
    let mut args = std::env::args_os().skip(1);
    let mut first = args.next();
    // Started by the version that this one has replaced
    if first.as_deref() == Some("--after".as_ref()) {
        if let Some(p) = args.next().and_then(|p| p.to_str()?.parse().ok()) {
            bifold_core::update::wait_for(p);
        }
        first = args.next();
    }
    // Opened again as administrator
    let mut side = 0;
    if first.as_deref() == Some("--side".as_ref()) {
        side = args.next().is_some_and(|s| s == "1") as usize;
        first = args.next();
    }
    let mut note = None;
    if first.as_deref() == Some("--finish".as_ref()) {
        note = args.next().zip(args.next().and_then(|s| s.into_string().ok()));
        first = args.next();
    }
    let first = first.map(|a| if std::path::Path::new(&a).exists() { std::path::absolute(&a).map_or(a, Into::into) } else { a });
    let pictures = args.next().and_then(|p| std::path::absolute(p).ok());
    // Windows looks for programs and libraries in the current folder, which may be anyone's.
    let _ = std::env::set_current_dir(app::system_dir());
    win::start();
    jobs::start();
    if first.as_deref() == Some("--self-test".as_ref()) {
        std::process::exit(selftest::run(pictures));
    }
    let first_time = !settings::file().exists();
    settings::load();
    app::start();
    if side == 1 {
        app::app().activate(1);
    }
    if let Some(p) = first {
        app::app().panel().typed(&p.to_string_lossy());
    }
    if let Some((file, sum)) = note {
        app::app().finish(file.as_ref(), &sum);
    }
    app::app().offer_to_continue();
    choices::look_for_the_folder();
    updates::start(first_time);
    while win::step() {}
    bifold_core::remote::stop();
}
#[cfg(not(windows))]
fn main() {
    eprintln!("This front end is for Windows. On a Mac, use scripts/package-macos.sh.");
}
