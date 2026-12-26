//! Connections to servers and cloud storage. The engine does the work with
//! rclone, which is fetched once, when somebody first asks for a connection.

use bifold_core::i18n::tr;
use bifold_core::t;
use gtk::prelude::FileExt;
use crate::app::{app, home, program};
use crate::form::{self, Field, choice, confirm, tell, text};
use crate::jobs::{self, Show};
use crate::panel::folder;
use crate::{secret, settings};
use bifold_core::archive::{self, Extract};
use bifold_core::error::{Error, Kind, Result};
use bifold_core::job::JobCtl;
use bifold_core::ops::Options;
use bifold_core::tools::{Algorithm, checksum};
use bifold_core::{platform, remote};
use serde_json::{Map, Value, json};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

const VERSION: &str = "1.76.1";
#[cfg(target_arch = "aarch64")]
const BUILD: (&str, &str) = ("linux-arm64", "3eef4b7ed3f71f9d8c37ab63939caafb35f61441819bb91c53b4ce5c1181c698");
#[cfg(target_arch = "x86_64")]
const BUILD: (&str, &str) = ("linux-amd64", "76e009a1d5d9325eeec3f9e0f6140c48f7b06a8cc66cec4d8ce8f1024ffa6c31");
#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
const BUILD: (&str, &str) = ("", "");
const NOT_SET_UP: &str = "Connections to servers are not set up yet. Choose Go › Connect to Server to begin.";
static READY: Mutex<bool> = Mutex::new(false);

/// Where the program and the encrypted sign-in details live. Tests use another place.
fn place() -> PathBuf {
    match std::env::var_os("BIFOLD_SETTINGS") {
        Some(p) => PathBuf::from(p).with_file_name("servers"),
        None => gtk::glib::user_data_dir().join("bifold").join("servers"),
    }
}
fn own() -> PathBuf {
    place().join(format!("rclone-{VERSION}")).join("rclone")
}
/// Make the engine ready. Never on the main thread: it may wait for the password store.
pub fn prepare() -> Result<()> {
    let mut ready = READY.lock().unwrap_or_else(|e| e.into_inner());
    if *ready {
        return Ok(());
    }
    let mut last = Error::new(Kind::Unsupported, NOT_SET_UP);
    for p in [Some(own()).filter(|p| p.is_file()), program("rclone")].into_iter().flatten() {
        let secret = match std::env::var("BIFOLD_TEST_SECRET") {
            Ok(s) if std::env::var_os("BIFOLD_SETTINGS").is_some() => s,
            _ => secret::key()?,
        };
        match remote::configure(p, place(), secret) {
            Ok(_) => {
                *ready = true;
                return Ok(());
            }
            // Too old: the next one, or the offer to fetch it
            Err(e) if e.kind == Kind::Unsupported => last = Error::new(Kind::Unsupported, NOT_SET_UP),
            Err(e) => last = e,
        }
    }
    Err(last)
}
/// Download rclone, check that it is exactly the file it should be, and unpack it.
fn install(c: &JobCtl) -> Result<()> {
    let tool = program("curl").ok_or_else(|| Error::new(Kind::NotFound, "The program “curl” is needed for the download. Install it with your system’s software manager"))?;
    c.phase("Downloading rclone");
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(place())?;
    let work = tempfile::Builder::new().prefix("unpack-").tempdir_in(place())?;
    let zip = work.path().join("rclone.zip");
    let mut p = Command::new(tool)
        .args(["--proto", "=https", "--proto-redir", "=https", "--fail", "--location", "--silent", "--max-filesize", "200000000", "--connect-timeout", "20", "--output"])
        .arg(&zip)
        .arg(format!("https://downloads.rclone.org/v{VERSION}/rclone-v{VERSION}-{}.zip", BUILD.0))
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    let done = loop {
        if let Some(s) = p.try_wait()? {
            break s;
        }
        if let Err(e) = c.checkpoint() {
            let _ = p.kill();
            let _ = p.wait();
            return Err(e);
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    if !done.success() {
        return Err(Error::new(Kind::Io, "The download is not available at the moment. Check the internet connection"));
    }
    unpack(c, &zip, BUILD.1)
}
fn unpack(c: &JobCtl, zip: &Path, sha256: &str) -> Result<()> {
    if checksum(c, zip, Algorithm::Sha256)? != sha256 {
        return Err(Error::new(Kind::Unsafe, "The download is not the expected file, so it was not used"));
    }
    let out = zip.with_file_name("out");
    std::fs::create_dir(&out)?;
    let x = Extract { archive: zip.into(), dest: out.clone(), ..Extract::default() };
    if let Some(e) = archive::extract(c, &x, &Options::default())?.errors.into_iter().next() {
        return Err(e);
    }
    let file = std::fs::read_dir(&out)?.flatten().map(|d| d.path().join("rclone")).find(|p| p.is_file()).ok_or_else(|| Error::new(Kind::Io, "The download could not be unpacked"))?;
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755))?;
    std::fs::create_dir_all(own().parent().unwrap_or(&own()))?;
    std::fs::rename(file, own())?;
    let _ = platform::sync_path(&own());
    Ok(())
}

// ---------------------------------------------------------------- services

struct Ask {
    key: &'static str,
    label: &'static str,
    value: &'static str,
    secret: bool,
    optional: bool,
    choices: &'static [(&'static str, &'static str)],
}
const fn ask(key: &'static str, label: &'static str, value: &'static str) -> Ask {
    Ask { key, label, value, secret: false, optional: false, choices: &[] }
}
const fn maybe(a: Ask) -> Ask {
    Ask { optional: true, ..a }
}
const fn hidden(a: Ask) -> Ask {
    Ask { secret: true, ..a }
}
struct Service {
    title: &'static str,
    kind: &'static str,
    note: &'static str,
    /// Signs in on the provider's own page, in the browser.
    browser: bool,
    asks: &'static [Ask],
    fixed: &'static [(&'static str, &'static str)],
}
const SERVICES: &[Service] = &[
    Service { title: "SFTP (SSH server)", kind: "sftp", browser: false, note: "Leave the password empty to use a key file, and that empty too for the keys of your SSH agent.", fixed: &[], asks: &[
        ask("host", "Server:", ""), ask("port", "Port:", "22"), ask("user", "User name:", ""), maybe(hidden(ask("pass", "Password:", ""))),
        maybe(ask("key_file", "Key file:", "")), maybe(hidden(ask("key_file_pass", "Key passphrase:", ""))), maybe(ask("folder", "Start in:", "")),
    ] },
    Service { title: "Google Drive", kind: "drive", browser: true, note: "Your browser opens to sign in at Google. Without a client ID of your own, access goes through one that all rclone users share. Google limits new sign-ins through it, so it may refuse yours (“rate limit”), and has announced that it will stop working.", fixed: &[("scope", "drive")], asks: &[
        maybe(ask("client_id", "Own client ID:", "")), maybe(hidden(ask("client_secret", "Client secret:", ""))),
    ] },
    Service { title: "OneDrive", kind: "onedrive", browser: true, note: "Your browser opens to sign in. Bifold never sees your password.", fixed: &[], asks: &[] },
    Service { title: "Dropbox", kind: "dropbox", browser: true, note: "Your browser opens to sign in. Bifold never sees your password.", fixed: &[], asks: &[] },
    Service { title: "S3 storage", kind: "s3", browser: false, note: "Leave the endpoint empty for Amazon, and the bucket empty to list them all.", fixed: &[("directory_markers", "true"), ("no_check_bucket", "true")], asks: &[
        Ask { choices: &[("AWS", "Amazon S3"), ("Cloudflare", "Cloudflare R2"), ("Wasabi", "Wasabi"), ("DigitalOcean", "DigitalOcean Spaces"), ("Minio", "MinIO"), ("Other", "Other")], ..ask("provider", "Provider:", "") },
        maybe(ask("endpoint", "Endpoint:", "")), maybe(ask("region", "Region:", "")), ask("access_key_id", "Access key ID:", ""), hidden(ask("secret_access_key", "Secret access key:", "")), maybe(ask("folder", "Bucket:", "")),
    ] },
    Service { title: "WebDAV and Nextcloud", kind: "webdav", browser: false, note: "For Nextcloud the address looks like https://cloud.example.com/remote.php/dav/files/name", fixed: &[], asks: &[
        ask("url", "Address:", "https://"), Ask { choices: &[("nextcloud", "Nextcloud"), ("owncloud", "ownCloud"), ("other", "Other")], ..ask("vendor", "Server type:", "") },
        ask("user", "User name:", ""), hidden(ask("pass", "Password:", "")),
    ] },
    Service { title: "FTP", kind: "ftp", browser: false, note: "FTP is old and often unprotected. Prefer SFTP where the server offers it.", fixed: &[], asks: &[
        ask("host", "Server:", ""), ask("port", "Port:", "21"), ask("user", "User name:", ""), hidden(ask("pass", "Password:", "")),
        Ask { choices: &[("true", "Required (TLS)"), ("false", "None – password is sent readable")], ..ask("explicit_tls", "Encryption:", "") }, maybe(ask("folder", "Start in:", "")),
    ] },
];

/// Go › Connect to Server.
pub fn connect() {
    jobs::run("", Show::quietly(&app().window), |_| prepare(), |r| match r {
        Ok(()) => choose(),
        Err(e) if e.kind == Kind::Unsupported && !BUILD.0.is_empty() => {
            let about = t!("Bifold connects with rclone {}, a free, open source program. It is downloaded once from rclone.org (about 30 MB) and checked before use. Bifold downloads nothing else.", VERSION);
            if form::ask(&app().window, "Set up connections to servers?", &about, vec![], &["Download", "Cancel"]).is_some() {
                jobs::run("Download rclone", Show::over(&app().window), install, |r| match r {
                    Ok(()) => connect(),
                    Err(e) if e.is_cancelled() => {}
                    Err(e) => tell(&app().window, "Connections could not be set up", &e.to_string()),
                });
            }
        }
        Err(e) => tell(&app().window, "Connections are not available", &e.to_string()),
    });
}
fn choose() {
    let names: Vec<_> = SERVICES.iter().map(|s| s.title).collect();
    if let Some(a) = form::ask(&app().window, "Connect to Server", "", vec![choice("Service:", &names, 0)], &["Continue", "Cancel"]) {
        fill(&SERVICES[a.at(0)], vec![]);
    }
}
/// Google's pages in the order they are needed, and what to do there
const STEPS: [(&str, &str); 6] = [
    ("https://console.cloud.google.com/projectcreate", "1. Create a project. Any name will do. On each page that follows, check that its name is shown at the top: Google may switch to an older project."),
    ("https://console.cloud.google.com/apis/library/drive.googleapis.com", "2. Switch on the Google Drive API with “Enable”."),
    ("https://console.cloud.google.com/auth/overview", "3. Choose “Get started”. Enter a name and your own address, and choose “External”."),
    ("https://console.cloud.google.com/auth/branding", "4. Enter https://github.com/egd-eduardo/bifold as the home page and https://github.com/egd-eduardo/bifold#promises as the privacy policy. Add github.com under “Authorized domains” and save."),
    ("https://console.cloud.google.com/auth/audience", "5. Choose “Publish app” and confirm; otherwise the sign-in ends after a week. If the button is grey, step 4 is not complete."),
    ("https://console.cloud.google.com/auth/clients", "6. Create a client of the type “Desktop app” and download its JSON file. Then load it here."),
];
/// How to get a client ID of one's own at Google.
fn explain(s: &'static Service, now: Vec<String>) {
    let mut f: Vec<_> = STEPS.iter().map(|(url, t)| Field::Step { text: tr(t).into(), url }).collect();
    f.push(Field::Note(tr("When you sign in, Google warns that it has not verified the app. That is expected, because the app is your own. Bifold keeps the details encrypted. Delete the downloaded file afterwards, or keep it safe: it contains a secret. If the first sign-in fails, wait a few minutes and try again: Google’s settings can take a while.").into()));
    let about = "With a client ID of your own, only you count towards Google’s limits. It is free and is set up once, on Google’s pages:";
    match form::ask(&app().window, "Your own client ID for Google Drive", about, f, &["Load Google’s File…", "Back"]) {
        Some(a) if a.button == 0 => pick(s, now),
        _ => fill(s, now),
    }
}
fn pick(s: &'static Service, now: Vec<String>) {
    let kind = gtk::FileFilter::new();
    kind.add_suffix("json");
    let d = gtk::FileDialog::builder().modal(true).default_filter(&kind).build();
    d.open(Some(&app().window), gtk::gio::Cancellable::NONE, move |f| match f.ok().and_then(|f| f.path()) {
        Some(p) => load(s, now, p),
        None => fill(s, now),
    });
}
fn load(s: &'static Service, mut now: Vec<String>, p: PathBuf) {
    jobs::run("", Show::quietly(&app().window), move |_| remote::google_client(&p), move |r| match r {
        Ok(c) => {
            now.resize(s.asks.len() + 1, String::new());
            for (i, a) in s.asks.iter().enumerate() {
                match a.key {
                    "client_id" => now[i + 1] = c.client_id.clone(),
                    "client_secret" => now[i + 1] = c.client_secret.clone(),
                    _ => {}
                }
            }
            fill(s, now);
        }
        Err(e) => {
            if form::ask(&app().window, "The file could not be used", &e.to_string(), vec![], &["Go Back", "Cancel"]).is_some() {
                fill(s, now);
            }
        }
    });
}
/// For the self-test, which cannot use the system's window for choosing a file
pub fn load_google(p: PathBuf) {
    SERVICES.iter().find(|s| s.kind == "drive").inspect(|s| load(s, vec![], p));
}
/// Ask for the details. `before` holds what was filled in when something was wrong with it.
fn fill(s: &'static Service, before: Vec<String>) {
    let h = &app().window;
    let was = |i: usize, d: &str| before.get(i).cloned().unwrap_or_else(|| d.to_string());
    let mut f = vec![text("Name in Bifold:", was(0, ""))];
    for (i, a) in s.asks.iter().enumerate() {
        f.push(if a.choices.is_empty() { Field::Text { label: tr(a.label), value: was(i + 1, a.value), secret: a.secret } } else { choice(a.label, &a.choices.iter().map(|c| c.1).collect::<Vec<_>>(), was(i + 1, "0").parse().unwrap_or(0)) });
    }
    let google = s.kind == "drive";
    let buttons: &[&str] = if google { &["Connect", "Load Google’s File…", "Get a Client ID…", "Cancel"] } else { &["Connect", "Cancel"] };
    let Some(a) = form::ask(h, s.title, s.note, f, buttons) else { return };
    let now: Vec<String> = (0..=s.asks.len()).map(|i| a.text(i).to_string()).collect();
    match a.button {
        1 => return pick(s, now),
        2 => return explain(s, now),
        _ => {}
    }
    let again = |title: &str, message: &str| if form::ask(&app().window, title, message, vec![], &["Go Back", "Cancel"]).is_some() { fill(s, now.clone()) };
    let mut p: Map<String, Value> = s.fixed.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
    let mut start = String::new();
    for (i, q) in s.asks.iter().enumerate() {
        let v = a.text(i + 1);
        let v = if q.secret && !google { v } else { v.trim() };
        if !q.choices.is_empty() {
            p.insert(q.key.into(), json!(q.choices[a.at(i + 1).min(q.choices.len() - 1)].0));
        } else if v.is_empty() || v == "https://" {
            if !q.optional {
                return again(&t!("{} is missing", tr(q.label).trim_end_matches(':')), "Fill it in to connect.");
            }
        } else if q.key == "folder" {
            start = v.into();
        } else {
            let v = if q.key == "key_file" { v.strip_prefix("~/").map_or(v.to_string(), |r| home().join(r).display().to_string()) } else { v.to_string() };
            p.insert(q.key.into(), json!(v));
        }
    }
    if google && p.contains_key("client_id") != p.contains_key("client_secret") {
        let q = &s.asks[p.contains_key("client_id") as usize];
        return again(&t!("{} is missing", tr(q.label).trim_end_matches(':')), "Fill in both, or leave both empty.");
    }
    let mut name = a.text(0).trim().to_string();
    if name.is_empty() {
        name = p.get("host").and_then(Value::as_str).unwrap_or(s.title.split(" (").next().unwrap_or(s.title)).to_string();
    }
    if p.get("url").and_then(Value::as_str).is_some_and(readable) && !confirm(h, "Send the password unprotected?", "The address begins with http://, so everyone on the way to the server can read your password and files. Use https:// if the server offers it.", "Connect Anyway") {
        return fill(s, now);
    }
    if s.kind != "sftp" {
        return go(s, name, p, start, now);
    }
    let host = p.get("host").and_then(Value::as_str).unwrap_or("").to_string();
    let Some(port) = p.get("port").and_then(Value::as_str).and_then(|v| v.parse::<u16>().ok()).filter(|n| *n > 0) else { return again("The port is not valid", "It is a number, usually 22.") };
    if !p.contains_key("pass") && !p.contains_key("key_file") {
        p.insert("key_use_agent".into(), json!("true"));
    }
    let x = host.clone();
    jobs::run(&t!("Ask “{}” who it is", host), Show::over(h), move |_| remote::host_key(&x, port), move |r| match r {
        Err(e) => {
            if form::ask(&app().window, &t!("“{}” did not answer", host), &e.to_string(), vec![], &["Go Back", "Cancel"]).is_some() {
                fill(s, now);
            }
        }
        Ok(k) => {
            p.insert("host_keys".into(), json!(k.key));
            p.insert("host_key_algorithms".into(), json!(k.algorithms));
            let m = t!("“{}” identifies itself with this key:\n\n{}\n\nCompare it with what the server’s owner told you. Bifold remembers it, and refuses to connect if it ever changes.", host, k.fingerprint);
            if confirm(&app().window, "Is this the right server?", &m, "Trust and Connect") {
                go(s, name, p, start, now);
            }
        }
    });
}
/// A password would cross the network as it is. This computer itself is fine.
pub fn readable(url: &str) -> bool {
    let u = url.to_lowercase();
    if u.starts_with("https://") {
        return false;
    }
    let rest = u.split_once("://").map_or(u.as_str(), |r| r.1);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("").rsplit('@').next().unwrap_or("");
    let host = if host.starts_with('[') { host.split(']').next().unwrap_or("").trim_start_matches('[') } else { host.split(':').next().unwrap_or("") };
    !["localhost", "127.0.0.1", "::1"].contains(&host)
}
fn go(s: &'static Service, name: String, p: Map<String, Value>, start: String, now: Vec<String>) {
    let title = if s.browser { t!("Waiting for you to sign in to {} in your browser", s.title) } else { t!("Connect to “{}”", name) };
    let n = name.clone();
    jobs::run(&title, Show::over(&app().window), move |c| remote::connect(c, &n, s.kind, p, &start), move |r| match r {
        Ok(path) => {
            settings::update(|s| if !s.servers.contains(&name) { s.servers.push(name) });
            app().panel().go(folder(path), None);
        }
        Err(e) if e.is_cancelled() => {}
        Err(e) => {
            if form::ask(&app().window, &t!("“{}” could not be connected", name), &e.to_string(), vec![], &["Go Back", "Cancel"]).is_some() {
                fill(s, now);
            }
        }
    });
}
/// Whether a place is on this server.
fn on(p: &Path, name: &str) -> bool {
    p.to_str().and_then(|p| p.strip_prefix(remote::SCHEME)).and_then(|p| p.split('/').next()) == Some(name)
}
/// Go › Remove Server.
pub fn remove() {
    let all = settings::with(|s| s.servers.clone());
    let h = &app().window;
    if all.is_empty() {
        return tell(h, "There are no servers", "Add one with Go › Connect to Server.");
    }
    let Some(a) = form::ask(h, "Remove Server", "Bifold forgets the connection and its sign-in details. Nothing on the server changes.", vec![choice("Server:", &all.iter().map(String::as_str).collect::<Vec<_>>(), 0)], &["Remove", "Cancel"]) else { return };
    let name = all[a.at(0)].clone();
    let n = name.clone();
    jobs::run("Remove server", Show::over(h), move |_| prepare().and_then(|_| remote::disconnect(&n)), move |r| match r {
        Ok(()) => {
            settings::update(|s| s.servers.retain(|x| *x != name));
            for p in &app().panels {
                if on(&p.at().path, &name) {
                    p.go(folder(home()), None);
                }
            }
        }
        Err(e) => tell(&app().window, "The server was not removed", &e.to_string()),
    });
}
