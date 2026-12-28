//! Settings on disk: JSON, written atomically, with the last good copy kept.

use crate::error::{At, Error, Result};
use serde::{Serialize, de::DeserializeOwned};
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
/// Everything in `given` that fits, and the standard for the rest: one bad or
/// unknown entry never costs the whole file.
pub fn merge<T: Serialize + DeserializeOwned + Default>(given: &Value) -> T {
    let mut all = serde_json::to_value(T::default()).unwrap_or_default();
    for (k, v) in given.as_object().into_iter().flatten() {
        let Some(old) = all.get_mut(k).map(|o| std::mem::replace(o, v.clone())) else { continue };
        if T::deserialize(&all).is_err() {
            all[k] = old;
        }
    }
    T::deserialize(&all).unwrap_or_default()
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
    // Older settings on Windows and Linux do not have the first.
    if v.get("bifold").is_none() && v.get("revision").is_none() {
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    #[serde(default)]
    struct Some3 {
        a: u32,
        b: Option<[i32; 4]>,
        c: String,
    }
    impl Default for Some3 {
        fn default() -> Self {
            Some3 { a: 7, b: None, c: "c".into() }
        }
    }
    #[test]
    fn one_bad_entry_costs_only_itself() {
        let v = serde_json::json!({ "a": 1, "b": [1, 2], "c": "kept", "from elsewhere": true });
        assert_eq!(merge::<Some3>(&v), Some3 { a: 1, b: None, c: "kept".into() });
        assert_eq!(merge::<Some3>(&Value::Null), Some3::default());
        assert_eq!(merge::<Some3>(&serde_json::json!({ "b": [1, 2, 3, 4] })).b, Some([1, 2, 3, 4]));
    }
}
