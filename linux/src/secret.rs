//! One password in the desktop's own safe (the freedesktop Secret Service,
//! which GNOME Keyring, KWallet and KeePassXC provide). Spoken over D-Bus
//! directly, so that no library has to be installed for it.

use bifold_core::i18n::tr;
use bifold_core::t;
use bifold_core::error::{Error, Kind, Result};
use gtk::glib::variant::{ObjectPath, Variant};
use gtk::prelude::*;
use gtk::{gio, glib};
use std::collections::HashMap;
use std::io::Read;

const NAME: &str = "org.freedesktop.secrets";
const ROOT: &str = "/org/freedesktop/secrets";
const PATIENCE: i32 = 120_000;

fn refused(why: &str) -> Error {
    Error::new(Kind::PermissionDenied, t!("Bifold keeps the key to your connections in your desktop's password store, which did not open. {}", why))
}
struct Safe {
    bus: gio::DBusConnection,
    session: ObjectPath,
}
impl Safe {
    fn call(&self, path: &str, interface: &str, method: &str, args: &Variant) -> Result<Variant> {
        call(&self.bus, path, interface, method, args)
    }
    /// Let the person open what is locked, on the store's own dialog.
    fn prompt(&self, path: &str) -> Result<()> {
        if path == "/" {
            return Ok(());
        }
        let (tx, rx) = std::sync::mpsc::channel::<bool>();
        // Signals arrive on the context of the thread that asks for them.
        let context = glib::MainContext::new();
        context.with_thread_default(|| {
            #[allow(deprecated)]
            let id = self.bus.signal_subscribe(Some(NAME), Some("org.freedesktop.Secret.Prompt"), Some("Completed"), Some(path), None, gio::DBusSignalFlags::NONE, move |_, _, _, _, _, v| {
                let _ = tx.send(v.child_value(0).get::<bool>().unwrap_or(true));
            });
            let r = self.call(path, "org.freedesktop.Secret.Prompt", "Prompt", &("",).to_variant());
            let end = std::time::Instant::now() + std::time::Duration::from_secs(PATIENCE as u64 / 1000);
            let mut dismissed = None;
            while r.is_ok() && dismissed.is_none() && std::time::Instant::now() < end {
                while context.iteration(false) {}
                dismissed = rx.recv_timeout(std::time::Duration::from_millis(30)).ok();
            }
            #[allow(deprecated)]
            self.bus.signal_unsubscribe(id);
            r?;
            if dismissed == Some(false) { Ok(()) } else { Err(refused(tr("Nobody unlocked it."))) }
        }).map_err(|e| refused(&e.to_string()))?
    }
}
fn call(bus: &gio::DBusConnection, path: &str, interface: &str, method: &str, args: &Variant) -> Result<Variant> {
    bus.call_sync(Some(NAME), path, interface, method, Some(args), None, gio::DBusCallFlags::NONE, PATIENCE, gio::Cancellable::NONE).map_err(|e| {
        refused(if e.matches(gio::DBusError::ServiceUnknown) { tr("None is running: install and start GNOME Keyring, KWallet or KeePassXC.") } else { e.message() })
    })
}
fn paths(v: &Variant) -> Vec<String> {
    v.iter().filter_map(|p| p.str().map(String::from)).collect()
}

/// The key to the saved sign-in details; made the first time. May wait for the
/// person, so never call it on the main thread.
pub fn key() -> Result<String> {
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).map_err(|e| refused(e.message()))?;
    // The bus is private to this person, so the plain form is what others use too.
    let v = call(&bus, ROOT, "org.freedesktop.Secret.Service", "OpenSession", &("plain", "".to_variant()).to_variant())?;
    let session = v.child_value(1).get::<ObjectPath>().ok_or_else(|| refused(""))?;
    let safe = Safe { bus, session };
    let about: HashMap<&str, &str> = [("application", "Bifold"), ("use", "server connections")].into();
    let v = safe.call(ROOT, "org.freedesktop.Secret.Service", "SearchItems", &(about.clone(),).to_variant())?;
    let (mut open, locked) = (paths(&v.child_value(0)), v.child_value(1));
    if open.is_empty() && locked.n_children() > 0 {
        let v = safe.call(ROOT, "org.freedesktop.Secret.Service", "Unlock", &Variant::tuple_from_iter([locked.clone()]))?;
        safe.prompt(v.child_value(1).str().unwrap_or("/"))?;
        open = paths(&locked);
    }
    if let Some(p) = open.first() {
        let v = safe.call(p, "org.freedesktop.Secret.Item", "GetSecret", &(&safe.session,).to_variant())?;
        let secret = v.child_value(0).child_value(2).get::<Vec<u8>>().unwrap_or_default();
        return String::from_utf8(secret).ok().filter(|s| s.len() >= 16).ok_or_else(|| refused(tr("The saved key cannot be read.")));
    }
    let mut random = [0u8; 32];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut random)).map_err(|_| refused(tr("There is no source of random numbers.")))?;
    let new: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let v = safe.call(ROOT, "org.freedesktop.Secret.Service", "ReadAlias", &("default",).to_variant())?;
    let home = v.child_value(0).str().unwrap_or("/").to_string();
    if home == "/" {
        return Err(refused(tr("It has no default store yet. Create one in the password program of your desktop.")));
    }
    let object = ObjectPath::try_from(home.as_str()).map_err(|_| refused(""))?;
    let v = safe.call(ROOT, "org.freedesktop.Secret.Service", "Unlock", &(vec![object],).to_variant())?;
    safe.prompt(v.child_value(1).str().unwrap_or("/"))?;
    let properties: HashMap<&str, Variant> = [("org.freedesktop.Secret.Item.Label", "Bifold server connections".to_variant()), ("org.freedesktop.Secret.Item.Attributes", about.to_variant())].into();
    let secret = (safe.session.clone(), Vec::<u8>::new(), new.as_bytes().to_vec(), "text/plain");
    let v = safe.call(&home, "org.freedesktop.Secret.Collection", "CreateItem", &(properties, secret, true).to_variant())?;
    safe.prompt(v.child_value(1).str().unwrap_or("/"))?;
    Ok(new)
}
