//! Settings on disk: JSON, written atomically, with the last good copy kept.

use crate::error::{At, Error, Result};
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

fn backup(path: &Path) -> PathBuf {
    path.with_extension("backup.json")
}
fn read(path: &Path) -> Option<Value> {
    serde_json::from_slice::<Value>(&fs::read(path).ok()?).ok().filter(Value::is_object)
}

/// Current settings; if they are missing or damaged, the last good copy.
pub fn load(path: &Path) -> Value {
    read(path).or_else(|| read(&backup(path))).unwrap_or_else(|| Value::Object(Default::default()))
}
pub fn save(path: &Path, v: &Value) -> Result<()> {
    if !v.is_object() {
        return Err(Error::invalid("Settings must be a JSON object"));
    }
    let dir = path.parent().ok_or_else(|| Error::invalid("Invalid settings path"))?;
    fs::create_dir_all(dir).at(dir)?;
    // Only a readable file may become the backup, never a damaged one.
    if read(path).is_some() {
        let _ = fs::copy(path, backup(path));
    }
    write_atomic(path, &serde_json::to_vec_pretty(v).map_err(|e| Error::invalid(e.to_string()))?)
}
/// Read a settings file chosen by the user, refusing anything that is not one.
pub fn import(path: &Path) -> Result<Value> {
    let mut v: Value = serde_json::from_slice(&fs::read(path).at(path)?)
        .map_err(|_| Error::invalid("This file does not contain Bifold settings").at(path))?;
    if v.get("bifold").is_none() {
        return Err(Error::invalid("This file does not contain Bifold settings").at(path));
    }
    crate::addons::switch_off(&mut v);
    Ok(v)
}
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut t = tempfile::NamedTempFile::new_in(dir).at(dir)?;
    t.write_all(data).at(path)?;
    t.as_file().sync_all().at(path)?;
    t.persist(path).map_err(|e| Error::from(e.error).at(path))?;
    Ok(())
}
