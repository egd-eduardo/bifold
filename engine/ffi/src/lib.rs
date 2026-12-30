//! C ABI over `bifold-core`. See `include/bifold.h` for the contract.
//!
//! Safety: callers uphold the header's contract (valid NUL-terminated strings,
//! live handles, one thread per listing). No panic crosses the boundary.
#![allow(clippy::missing_safety_doc)]

use bifold_core::{
    addons, admin, archive, compare,
    criteria::Criteria, disguise,
    error::{Error, Kind, Result},
    found, help, history, i18n, look,
    job::{Answer, Event, JobCtl},
    listing::{Listing, Location, SortKey},
    ops, platform, remote, search, store, tools, update, view,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

fn to_c(s: String) -> *mut c_char {
    CString::new(s.replace('\0', "\u{fffd}")).unwrap_or_default().into_raw()
}
unsafe fn from_c<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() { None } else { unsafe { CStr::from_ptr(p) }.to_str().ok() }
}
fn shielded<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|p| {
        let m = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()));
        Err(Error::new(Kind::Io, format!("Internal error: {}", m.unwrap_or_default())))
    })
}
fn reply(r: Result<Value>) -> *mut c_char {
    to_c(match r {
        Ok(v) => json!({ "ok": v }),
        Err(e) => json!({ "err": e }),
    }
    .to_string())
}
fn parse<T: DeserializeOwned>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|e| Error::invalid(format!("Malformed request: {e}")))
}
unsafe fn request<T: DeserializeOwned>(p: *const c_char) -> Result<T> {
    let s = unsafe { from_c(p) }.ok_or_else(|| Error::invalid("Request is not valid UTF-8"))?;
    let v: Value = serde_json::from_str(s).map_err(|e| Error::invalid(format!("Malformed request: {e}")))?;
    let elsewhere = v["op"].as_str().is_some_and(|op| !WORKS_ON_SERVERS.contains(&op)) && names_a_server(&v);
    if elsewhere { Err(remote::elsewhere()) } else { parse(v) }
}
/// Everything else would take a place on a server for a path on this computer.
const WORKS_ON_SERVERS: [&str; 9] = ["copy", "move", "transfer_to", "delete", "measure", "rename", "make_dir", "make_file", "save_settings"];
fn names_a_server(v: &Value) -> bool {
    match v {
        Value::String(s) => remote::is_remote(s.as_ref()),
        Value::Array(a) => a.iter().any(names_a_server),
        Value::Object(o) => o.values().any(names_a_server),
        _ => false,
    }
}
fn out(v: impl serde::Serialize) -> Result<Value> {
    serde_json::to_value(v).map_err(|e| Error::invalid(e.to_string()))
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Call {
    Rename { path: PathBuf, name: String },
    MakeDir { parent: PathBuf, name: String },
    MakeFile { parent: PathBuf, name: String },
    MakeLink { parent: PathBuf, name: String, target: PathBuf },
    SetAttributes { path: PathBuf, change: ops::AttrChange },
    Probe { path: PathBuf },
    Text { path: PathBuf, offset: u64, max: usize, encoding: Option<String> },
    Hex { path: PathBuf, offset: u64, rows: usize },
    ArchiveFormat { path: PathBuf, by_content: bool },
    PreviewRename { paths: Vec<PathBuf>, rule: tools::RenameRule },
    BatchRename { paths: Vec<PathBuf>, rule: tools::RenameRule },
    Propose { states: Vec<compare::State>, direction: compare::Direction },
    LoadSettings { path: PathBuf },
    SaveSettings { path: PathBuf, value: Value },
    ImportSettings { path: PathBuf },
    ConfigureRemotes { program: PathBuf, dir: PathBuf, secret: String },
    ConfigureHistory { dir: PathBuf, keep: bool },
    History,
    /// What "Undo" or "Redo" would take back; null if nothing.
    NextUndo { redo: bool },
    PreviewUndo { id: u64 },
    ClearHistory,
    /// A copy or move that was cut off, to offer its continuation.
    Interrupted,
    LeaveInterrupted { id: u64 },
    /// What a command of the person's own starts, and whether it can.
    AboutAddon { addon: addons::Addon },
    NewAddonId,
    /// Which texts fit what was typed, the best first.
    Rank { typed: String, items: Vec<String> },
    /// What is misleading about a name, and the name without its tricks.
    Disguise { name: String },
    /// After an update: remove what is left of it.
    Started { exe: PathBuf, dir: PathBuf },
    /// Open this app again as soon as it has closed.
    Reopen { exe: PathBuf },
    /// A list of files for a panel; answers with its location.
    KeepFound { root: PathBuf, paths: Vec<PathBuf> },
    /// Whether steps with administrator rights need no password now.
    AdminActive,
    /// Gives the rights back; false while something is still being done with them.
    AdminLeave,
    Languages,
    /// The colours of the lists that follow from a look; null for the system’s.
    Look { look: look::Look },
    /// What a changed scheme or colour makes of it
    AnswerLook { look: look::Look, scheme: String, colours: look::Colours },
    Schemes,
    Help,
    FindHelp { typed: String },
    /// The first of these that exists; answers with everything it says.
    UseLanguage { wanted: Vec<String> },
    Version,
}
fn call(c: Call) -> Result<Value> {
    use Call::*;
    match c {
        Rename { path, name } => out(ops::rename(&path, &name)?),
        MakeDir { parent, name } => out(ops::make_dir(&parent, &name)?),
        MakeFile { parent, name } => out(ops::make_file(&parent, &name)?),
        MakeLink { parent, name, target } => out(ops::make_link(&parent, &name, &target)?),
        SetAttributes { path, change } => out(ops::set_attributes(&path, &change)?),
        Probe { path } => out(view::probe(&path)?),
        Text { path, offset, max, encoding } => out(view::text(&path, offset, max, encoding.as_deref())?),
        Hex { path, offset, rows } => out(view::hex(&path, offset, rows)?),
        ArchiveFormat { path, by_content } => {
            out(if by_content { archive::Format::detect(&path) } else { archive::Format::from_name(&path) })
        }
        PreviewRename { paths, rule } => out(tools::preview_rename(&paths, &rule)?),
        BatchRename { paths, rule } => out(tools::batch_rename(&paths, &rule)?),
        Propose { states, direction } => out(states.into_iter().map(|s| compare::propose(s, direction)).collect::<Vec<_>>()),
        LoadSettings { path } => Ok(store::load(&path)),
        SaveSettings { path, value } => out(store::save(&path, &value)?),
        ImportSettings { path } => store::import(&path),
        ConfigureRemotes { program, dir, secret } => out(remote::configure(program, dir, secret)?),
        ConfigureHistory { dir, keep } => out(history::configure(&dir, keep)?),
        Started { exe, dir } => out(update::started(&exe, &dir)),
        Reopen { exe } => out(update::reopen(&exe)?),
        History => out(history::list()),
        NextUndo { redo } => out(history::next(redo)),
        PreviewUndo { id } => out(history::preview(id)?),
        Interrupted => out(history::interrupted()),
        LeaveInterrupted { id } => {
            history::leave_interrupted(id);
            Ok(Value::Null)
        }
        ClearHistory => {
            history::clear();
            out(())
        }
        AboutAddon { addon } => out(addons::about(&addon)),
        NewAddonId => out(addons::new_id()),
        Rank { typed, items } => out(addons::rank(&typed, &items)),
        Disguise { name } => Ok(json!({ "reasons": disguise::reasons(&name), "shown": disguise::shown(&name) })),
        KeepFound { root, paths } => out(found::keep(&root, &paths)?),
        AdminActive => out(admin::active()),
        AdminLeave => out(admin::leave()),
        Languages => Ok(i18n::LANGUAGES.iter().map(|l| json!({ "code": l.code, "name": l.name })).collect()),
        Look { look } => Ok(json!({ "shown": look.shown(), "offered": look.offered(), "hard_to_read": look.hard_to_read() })),
        AnswerLook { look, scheme, colours } => out(look.answered(&scheme, colours)),
        Schemes => Ok(look::SCHEMES.iter().map(|s| json!({ "name": s.name, "title": s.title })).collect()),
        Help => Ok(json!({ "topics": help::topics(), "overview": help::overview() })),
        FindHelp { typed } => out(help::find(&typed, &help::topics())),
        UseLanguage { wanted } => {
            i18n::choose(wanted);
            Ok(json!({ "code": i18n::current().code, "texts": i18n::catalog() }))
        }
        Version => out(update::VERSION),
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Work {
    Copy { sources: Vec<PathBuf>, dest: PathBuf, #[serde(default)] options: ops::Options },
    Move { sources: Vec<PathBuf>, dest: PathBuf, #[serde(default)] options: ops::Options },
    TransferTo { pairs: Vec<(PathBuf, PathBuf)>, moving: bool, #[serde(default)] options: ops::Options },
    Delete { paths: Vec<PathBuf>, permanent: bool, #[serde(default)] options: ops::Options },
    Measure { paths: Vec<PathBuf> },
    Extract { request: archive::Extract, #[serde(default)] options: ops::Options },
    CreateArchive { request: archive::Create },
    ModifyArchive { path: PathBuf, edit: archive::Edit, password: Option<String>, level: u32 },
    TestArchive { path: PathBuf, password: Option<String> },
    Search { query: search::Query },
    Compare { left: PathBuf, right: PathBuf, options: compare::CompareOptions },
    CompareFiles { left: PathBuf, right: PathBuf },
    Synchronise { left: PathBuf, right: PathBuf, steps: Vec<compare::Step>, permanent: bool },
    Checksums { paths: Vec<PathBuf>, algorithm: tools::Algorithm },
    VerifyChecksums { path: PathBuf },
    Split { path: PathBuf, dest: PathBuf, part: u64 },
    Join { path: PathBuf, dest: PathBuf },
    Duplicates { roots: Vec<PathBuf>, min_size: u64, hidden: bool },
    Usage { path: PathBuf },
    Undo { id: u64 },
    Continue { id: u64, #[serde(default)] options: ops::Options },
    RunAddon { addon: addons::Addon, scene: addons::Scene },
    Inspect { paths: Vec<PathBuf> },
    /// Null when this is the newest. `now` and `from` are for tests.
    FindUpdate { exe: PathBuf, now: Option<String>, from: Option<update::Source> },
    FetchUpdate { update: update::Update, dir: PathBuf, from: Option<update::Source> },
    InstallUpdate { update: update::Update, file: PathBuf, exe: PathBuf },
    // The same as the calls of these names, for places that take their time.
    Rename { path: PathBuf, name: String },
    MakeDir { parent: PathBuf, name: String },
    MakeFile { parent: PathBuf, name: String },
    HostKey { host: String, port: u16 },
    GoogleClient { path: PathBuf },
    Connections,
    Connect { name: String, kind: String, params: serde_json::Map<String, Value>, #[serde(default)] folder: String },
    Disconnect { name: String },
    /// Shows the password dialog of the system, unless the rights are there already.
    AdminEnter,
    AsAdmin { tasks: Vec<admin::Task> },
}
fn work(w: Work, c: &JobCtl) -> Result<Value> {
    use Work::*;
    match w {
        Copy { sources, dest, options } => out(ops::copy(c, &sources, &dest, &options)?),
        Move { sources, dest, options } => out(ops::move_items(c, &sources, &dest, &options)?),
        TransferTo { pairs, moving, options } => out(ops::transfer_to(c, &pairs, &options, moving)?),
        Delete { paths, permanent, options } => out(ops::delete(c, &paths, permanent, &options)?),
        Measure { paths } => out(paths.iter().map(|p| ops::measure(c, p)).collect::<Result<Vec<_>>>()?),
        Extract { request, options } => out(archive::extract(c, &request, &options)?),
        CreateArchive { request } => out(archive::create(c, &request)?),
        ModifyArchive { path, edit, password, level } => out(archive::modify(c, &path, &edit, password.as_deref(), level)?),
        TestArchive { path, password } => out(archive::test(c, &path, password.as_deref())?),
        Search { query } => out(search::search(c, &query)?),
        Compare { left, right, options } => out(compare::compare_dirs(c, &left, &right, &options)?),
        CompareFiles { left, right } => out(ops::first_difference(c, &left, &right)?),
        Synchronise { left, right, steps, permanent } => out(compare::synchronise(c, &left, &right, &steps, permanent)?),
        Checksums { paths, algorithm } => out(tools::checksums(c, &paths, algorithm)?),
        VerifyChecksums { path } => out(tools::verify(c, &path)?),
        Split { path, dest, part } => out(tools::split(c, &path, &dest, part)?),
        Join { path, dest } => out(tools::join(c, &path, &dest)?),
        Undo { id } => out(history::undo(c, id)?),
        Continue { id, options } => out(history::resume(c, id, &options)?),
        RunAddon { addon, scene } => out(addons::run(c, &addon, &scene)?),
        Inspect { paths } => out(disguise::inspect(c, &paths)?),
        FindUpdate { exe, now, from } => out(update::check(c, &from.unwrap_or_default(), now.as_deref().unwrap_or(update::VERSION), &exe)?),
        FetchUpdate { update, dir, from } => out(update::fetch(c, &from.unwrap_or_default(), &update, &dir)?),
        InstallUpdate { update, file, exe } => out(update::install(c, &update, &file, &exe)?),
        Usage { path } => out(bifold_core::usage::usage(c, &path)?),
        Duplicates { roots, min_size, hidden } => out(tools::duplicates(c, &roots, min_size, hidden)?),
        Rename { path, name } => out(ops::rename(&path, &name)?),
        MakeDir { parent, name } => out(ops::make_dir(&parent, &name)?),
        MakeFile { parent, name } => out(ops::make_file(&parent, &name)?),
        HostKey { host, port } => out(remote::host_key(&host, port)?),
        GoogleClient { path } => out(remote::google_client(&path)?),
        Connections => out(remote::connections()?),
        Connect { name, kind, params, folder } => out(remote::connect(c, &name, &kind, params, &folder)?),
        Disconnect { name } => out(remote::disconnect(&name)?),
        AdminEnter => {
            admin::enter(c)?;
            Ok(Value::Null)
        },
        AsAdmin { tasks } => out(admin::run_all(c, &tasks)?),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_call(req: *const c_char) -> *mut c_char {
    reply(shielded(|| call(unsafe { request(req) }?)))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_free(s: *mut c_char) {
    if !s.is_null() {
        drop(unsafe { CString::from_raw(s) });
    }
}

#[derive(Deserialize)]
struct Titled {
    title: Option<String>,
}
type Callback = extern "C" fn(*mut c_void, u64, *const c_char);
/// The context belongs to the caller, who promises it may cross threads.
#[derive(Clone, Copy)]
struct Target(Callback, *mut c_void);
unsafe impl Send for Target {}
unsafe impl Sync for Target {}
impl Target {
    fn send(&self, id: u64, v: Value) {
        if let Ok(s) = CString::new(v.to_string()) {
            (self.0)(self.1, id, s.as_ptr());
        }
    }
}

static JOBS: Mutex<Option<HashMap<u64, Arc<JobCtl>>>> = Mutex::new(None);
fn with_job(id: u64, f: impl FnOnce(&JobCtl)) {
    let j = JOBS.lock().unwrap().as_ref().and_then(|m| m.get(&id).cloned());
    if let Some(j) = j {
        f(&j);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_job_start(req: *const c_char, cb: Callback, ctx: *mut c_void) -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let target = Target(cb, ctx);
    let w = unsafe { request::<Work>(req) };
    // Under this name the work goes into the history, if it does not by itself.
    let title = unsafe { request::<Titled>(req) }.ok().and_then(|t| t.title);
    let ctl = Arc::new(JobCtl::new(move |e: Event| target.send(id, serde_json::to_value(e).unwrap_or_default())));
    JOBS.lock().unwrap().get_or_insert_default().insert(id, ctl.clone());
    std::thread::spawn(move || {
        let r = shielded(|| work(w?, &ctl));
        if let Some(t) = title {
            let report = r.as_ref().ok().and_then(|v| serde_json::from_value::<ops::Report>(v.clone()).ok());
            history::finish(&ctl, &t, r.as_ref().err(), report.as_ref());
        }
        JOBS.lock().unwrap().as_mut().map(|m| m.remove(&id));
        target.send(id, match r {
            Ok(v) => json!({ "event": "done", "data": v }),
            Err(e) => json!({ "event": "failed", "data": e }),
        });
    });
    id
}
#[unsafe(no_mangle)]
pub extern "C" fn bf_job_pause(id: u64) {
    with_job(id, |j| j.pause());
}
#[unsafe(no_mangle)]
pub extern "C" fn bf_job_resume(id: u64) {
    with_job(id, |j| j.resume());
}
#[unsafe(no_mangle)]
pub extern "C" fn bf_job_cancel(id: u64) {
    with_job(id, |j| j.cancel());
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_job_answer(id: u64, a: *const c_char) {
    match unsafe { request::<Answer>(a) } {
        Ok(a) => with_job(id, |j| j.answer(a)),
        Err(_) => with_job(id, |j| j.cancel()),
    }
}

/// Call first in `main`: -1 if this is the app, else this was its helper and the program ends with this.
#[unsafe(no_mangle)]
pub extern "C" fn bf_admin_serve() -> i32 {
    shielded(|| Ok(admin::serve())).ok().flatten().unwrap_or(-1)
}

type TrashFn = extern "C" fn(*const c_char, *mut *mut c_char) -> *mut c_char;
unsafe extern "C" {
    fn free(p: *mut c_void);
}
#[unsafe(no_mangle)]
pub extern "C" fn bf_set_trash(f: TrashFn) {
    platform::set_trasher(Box::new(move |p| {
        let c = CString::new(p.to_string_lossy().as_bytes()).map_err(|_| Error::invalid("Invalid path"))?;
        let mut at = std::ptr::null_mut();
        let e = f(c.as_ptr(), &mut at);
        if e.is_null() {
            // SAFETY: the header requires NULL or a malloc'ed, NUL-terminated path.
            let place = unsafe { from_c(at) }.map(PathBuf::from);
            unsafe { free(at.cast()) };
            return Ok(place);
        }
        // SAFETY: the header requires a malloc'ed, NUL-terminated message.
        let m = unsafe { CStr::from_ptr(e) }.to_string_lossy().into_owned();
        unsafe { free(e.cast()) };
        Err(Error::new(Kind::Io, m).at(p))
    }));
}

#[repr(C)]
pub struct BfRow {
    name: *const c_char,
    name_len: usize,
    size: u64,
    mtime: i64,
    btime: i64,
    mode: u32,
    flags: u32,
    selected: bool,
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_listing_open(loc: *const c_char, pw: *const c_char, err: *mut *mut c_char) -> *mut Listing {
    match shielded(|| Listing::open(unsafe { request::<Location>(loc) }?, unsafe { from_c(pw) })) {
        Ok(l) => Box::into_raw(Box::new(l)),
        Err(e) => {
            if !err.is_null() {
                unsafe { *err = to_c(json!(e).to_string()) };
            }
            std::ptr::null_mut()
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_listing_close(l: *mut Listing) {
    if !l.is_null() {
        drop(unsafe { Box::from_raw(l) });
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_listing_count(l: *const Listing) -> usize {
    unsafe { l.as_ref() }.map_or(0, |l| l.len())
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_listing_row(l: *const Listing, row: usize, o: *mut BfRow) -> bool {
    let Some((e, selected)) = unsafe { l.as_ref() }.and_then(|l| l.row(row)) else { return false };
    unsafe {
        *o = BfRow {
            name: e.name.as_ptr().cast(),
            name_len: e.name.len(),
            size: e.size,
            mtime: e.mtime,
            btime: e.btime,
            mode: e.mode,
            flags: e.flags,
            selected,
        }
    };
    true
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_listing_select(l: *mut Listing, row: usize, on: bool) {
    if let Some(l) = unsafe { l.as_mut() } {
        l.select_row(row, on);
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum ListCall {
    Reload { password: Option<String> },
    Sort { key: SortKey, descending: bool },
    Filter { criteria: Criteria, show_hidden: bool },
    SelectAll { on: bool },
    Invert,
    SelectNames { names: std::collections::HashSet<String> },
    Select { criteria: Criteria, on: bool },
    Selected,
    Find { name: String },
    FindPrefix { prefix: String, from: usize },
    SetSize { name: String, size: u64 },
    Stats,
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_listing_call(l: *mut Listing, req: *const c_char) -> *mut c_char {
    use ListCall::*;
    reply(shielded(|| {
        let l = unsafe { l.as_mut() }.ok_or_else(|| Error::invalid("No listing"))?;
        match parse(unsafe { request::<Value>(req) }?)? {
            Reload { password } => out(l.reload(password.as_deref())?),
            Sort { key, descending } => out(l.set_sort(key, descending)?),
            Filter { criteria, show_hidden } => out(l.set_filter(criteria, show_hidden)?),
            SelectAll { on } => {
                let _: () = l.select_all(on);
                out(())
            },
            Invert => {
                let _: () = l.invert();
                out(())
            },
            SelectNames { names } => {
                let _: () = l.select_names(&names);
                out(())
            },
            Select { criteria, on } => out(l.select_matching(&criteria, on)?),
            Selected => out(l.selected_names()),
            Find { name } => out(l.find(&name)),
            FindPrefix { prefix, from } => out(l.find_prefix(&prefix, from)),
            SetSize { name, size } => {
                let _: () = l.set_dir_size(&name, size);
                out(())
            },
            Stats => out(l.stats()),
        }
    }))
}
