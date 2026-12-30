#![allow(clippy::too_many_arguments, clippy::type_complexity)]

macro_rules! modules { ($($m:ident)*) => { $(#[cfg(target_os = "linux")] mod $m;)* } }
modules! { app bar command form help jobs palette panel preview rows secret selftest servers settings tools ui viewer }
#[cfg(target_os = "linux")]
#[path = "../../windows/src/format.rs"]
mod format;
#[cfg(target_os = "linux")]
#[path = "../../windows/src/addons.rs"]
mod addons;
#[cfg(target_os = "linux")]
#[path = "../../windows/src/choices.rs"]
mod choices;
#[cfg(target_os = "linux")]
#[path = "../../windows/src/updates.rs"]
mod updates;
#[cfg(target_os = "linux")]
#[path = "../../windows/src/peek.rs"]
mod peek;

#[cfg(target_os = "linux")]
fn main() {
    // As the helper with the rights of an administrator, nothing else happens.
    if let Some(code) = bifold_core::admin::serve() {
        std::process::exit(code);
    }
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if first.as_deref() == Some("--version".as_ref()) {
        return println!("Bifold {}", bifold_core::update::VERSION);
    }
    let first = first.map(|a| if std::path::Path::new(&a).exists() { std::path::absolute(&a).map_or(a, Into::into) } else { a });
    let pictures = args.next().and_then(|p| std::path::absolute(p).ok());
    // Desktops match the window with its menu entry by this name.
    gtk::glib::set_prgname(Some(ui::ID));
    gtk::glib::set_application_name("Bifold");
    if gtk::init().is_err() {
        eprintln!("Bifold needs a graphical desktop.");
        std::process::exit(1);
    }
    // GTK belongs to this thread, also between two rounds of the loop.
    let context = gtk::glib::MainContext::default();
    let _mine = context.acquire();
    ui::start();
    if first.as_deref() == Some("--self-test".as_ref()) {
        std::process::exit(selftest::run(pictures));
    }
    let first_time = !settings::file().exists();
    settings::load();
    app::start();
    if let Some(p) = first {
        app::app().panel().typed(&p.to_string_lossy());
    }
    gtk::glib::idle_add_local_once(move || {
        app::app().offer_to_continue();
        choices::look_for_the_folder();
        updates::start(first_time);
    });
    while !app::app().closed.get() {
        gtk::glib::MainContext::default().iteration(true);
    }
    bifold_core::remote::stop();
}
#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("This front end is for Linux. On a Mac, use scripts/package-macos.sh.");
}
