//! Where the settings are kept: in the person's folder, beside the program, or
//! in any other folder.
//!
//! A small file, `settings-place.json`, says so. It lies beside the program, so
//! that it travels with it on a USB stick; where that folder cannot be written
//! to, it lies in the person's folder. Without one, a program with
//! `portable.txt` beside it uses its own folder, and any other the person's.

use crate::error::{At, Error, Kind, Result};
use crate::store;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Component, Path, PathBuf};

const POINTER: &str = "settings-place.json";
pub const FILE: &str = "settings.json";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    User,
    Program,
    Folder(PathBuf),
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "settings", rename_all = "snake_case")]
enum Written {
    User,
    Program,
    Folder {
        path: PathBuf,
        /// The same from the folder of the program, since a USB stick may get another letter.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from_program: Option<PathBuf>,
    },
}
/// In the person's folder there may be several copies' choices to tell apart.
#[derive(Serialize, Deserialize)]
struct Pointer {
    #[serde(flatten)]
    to: Written,
    program: Option<PathBuf>,
}
/// The two folders that every copy of Bifold has
#[derive(Debug, Clone)]
pub struct Homes {
    pub program: PathBuf,
    pub user: PathBuf,
}

fn parts(p: &Path) -> Vec<Component<'_>> {
    p.components().collect()
}
/// The way from one folder to another on the same drive
fn relative(from: &Path, to: &Path) -> Option<PathBuf> {
    let (a, b) = (parts(from), parts(to));
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    // Nothing in common: another drive
    if same == 0 {
        return None;
    }
    Some(a[same..].iter().map(|_| Component::ParentDir).chain(b[same..].iter().copied()).collect())
}
/// `..` taken away by hand: asking the drive would give Windows names nobody types.
fn join(base: &Path, way: &Path) -> PathBuf {
    let mut p = base.to_path_buf();
    for c in way.components() {
        match c {
            Component::ParentDir => _ = p.pop(),
            Component::Normal(n) => p.push(n),
            _ => {}
        }
    }
    p
}
fn writable(dir: &Path) -> bool {
    tempfile::Builder::new().prefix(".bifold-").tempfile_in(dir).is_ok()
}

impl Homes {
    fn portable(&self) -> bool {
        self.program.join("portable.txt").exists()
    }
    /// Where the history, connections and downloads are. They belong to this
    /// copy and its computer, so they stay when the settings go elsewhere.
    pub fn base(&self) -> &Path {
        if self.portable() { &self.program } else { &self.user }
    }
    fn written(&self) -> Option<Written> {
        let read = |d: &Path| serde_json::from_slice::<Pointer>(&fs::read(d.join(POINTER)).ok()?).ok();
        read(&self.program).or_else(|| read(&self.user).filter(|p| p.program.as_ref() == Some(&self.program))).map(|p| p.to)
    }
    pub fn choice(&self) -> Choice {
        match self.written() {
            Some(Written::User) => Choice::User,
            Some(Written::Program) => Choice::Program,
            Some(Written::Folder { path, from_program }) => {
                // The way from the program first: on another computer the letter may be another drive's.
                let near = from_program.map(|w| join(&self.program, &w)).filter(|p| p.is_dir());
                Choice::Folder(near.unwrap_or(path))
            }
            None if self.portable() => Choice::Program,
            None => Choice::User,
        }
    }
    pub fn folder(&self, c: &Choice) -> PathBuf {
        match c {
            Choice::User => self.user.clone(),
            Choice::Program => self.program.clone(),
            Choice::Folder(p) => p.clone(),
        }
    }
    /// The chosen folder when it is not there, such as on a stick that was taken out.
    pub fn missing(&self) -> Option<PathBuf> {
        match self.choice() {
            Choice::Folder(p) if !p.is_dir() => Some(p),
            _ => None,
        }
    }
    pub fn file(&self) -> PathBuf {
        let dir = if self.missing().is_some() { self.base().to_path_buf() } else { self.folder(&self.choice()) };
        dir.join(FILE)
    }
    /// The file that a choice leads to, once it is certain that Bifold can write there.
    pub fn try_out(&self, c: &Choice) -> Result<PathBuf> {
        let dir = self.folder(c);
        if !dir.is_absolute() {
            return Err(Error::invalid("Type the whole path of the folder"));
        }
        fs::create_dir_all(&dir).at(&dir)?;
        if !writable(&dir) {
            return Err(Error::new(Kind::PermissionDenied, "Bifold may not write to this folder. Choose another one").at(&dir));
        }
        Ok(dir.join(FILE))
    }
    /// From now on, also after a restart. The files themselves are the caller's.
    pub fn choose(&self, c: &Choice) -> Result<()> {
        self.try_out(c)?;
        let (near, far) = (self.program.join(POINTER), self.user.join(POINTER));
        let usual = if self.portable() { Choice::Program } else { Choice::User };
        let here = writable(&self.program);
        if *c != usual || !here && near.exists() {
            let way = match c {
                Choice::User => Written::User,
                Choice::Program => Written::Program,
                Choice::Folder(p) => Written::Folder { path: p.clone(), from_program: relative(&self.program, p) },
            };
            let w = Pointer { to: way, program: (!here).then(|| self.program.clone()) };
            let to = if here { &near } else { &far };
            if let Some(d) = to.parent() {
                fs::create_dir_all(d).at(d)?;
            }
            store::write_atomic(to, &serde_json::to_vec_pretty(&w).map_err(|e| Error::invalid(e.to_string()))?)?;
        } else {
            remove(&near)?;
            // Of this copy only if it had nowhere else to write
            if !here {
                remove(&far)?;
            }
        }
        // What was written has to be what is found the next time.
        if self.folder(&self.choice()) == self.folder(c) { Ok(()) } else { Err(Error::new(Kind::PermissionDenied, "The choice could not be saved").at(&near)) }
    }
}
fn remove(p: &Path) -> Result<()> {
    match fs::remove_file(p) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Error::from(e).at(p)),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn homes(d: &Path) -> Homes {
        let h = Homes { program: d.join("stick/Bifold"), user: d.join("user/Bifold") };
        fs::create_dir_all(&h.program).unwrap();
        h
    }
    #[test]
    fn the_three_places() {
        let d = tempfile::tempdir().unwrap();
        let h = homes(d.path());
        assert_eq!((h.choice(), h.file()), (Choice::User, h.user.join(FILE)));
        h.choose(&Choice::Program).unwrap();
        assert_eq!(h.file(), h.program.join(FILE));
        assert_eq!(h.base(), h.user);
        let other = Choice::Folder(d.path().join("elsewhere/mine"));
        h.choose(&other).unwrap();
        assert_eq!((h.choice(), h.file()), (other, d.path().join("elsewhere/mine/settings.json")));
        h.choose(&Choice::User).unwrap();
        assert_eq!(h.file(), h.user.join(FILE));
        assert!(!h.program.join(POINTER).exists());
    }
    #[test]
    fn a_portable_copy_can_use_the_folder_of_the_person() {
        let d = tempfile::tempdir().unwrap();
        let h = homes(d.path());
        fs::write(h.program.join("portable.txt"), "").unwrap();
        assert_eq!((h.choice(), h.base()), (Choice::Program, h.program.as_path()));
        h.choose(&Choice::User).unwrap();
        assert_eq!((h.file(), h.base()), (h.user.join(FILE), h.program.as_path()));
        h.choose(&Choice::Program).unwrap();
        assert!(!h.program.join(POINTER).exists());
        assert_eq!(h.file(), h.program.join(FILE));
    }
    #[test]
    fn a_stick_may_be_somewhere_else_the_next_time() {
        let d = tempfile::tempdir().unwrap();
        let h = homes(d.path());
        h.choose(&Choice::Folder(d.path().join("stick/Settings"))).unwrap();
        fs::write(h.file(), "{}").unwrap();
        fs::rename(d.path().join("stick"), d.path().join("other")).unwrap();
        let moved = Homes { program: d.path().join("other/Bifold"), ..h.clone() };
        assert_eq!(moved.missing(), None);
        assert_eq!(moved.file(), d.path().join("other/Settings/settings.json"));
        // Taken out: the person's own folder until it is back
        fs::rename(d.path().join("other/Settings"), d.path().join("away")).unwrap();
        assert!(moved.missing().is_some());
        assert_eq!(moved.file(), h.user.join(FILE));
        fs::rename(d.path().join("away"), d.path().join("other/Settings")).unwrap();
        assert_eq!(moved.file(), d.path().join("other/Settings/settings.json"));
    }
    #[cfg(unix)]
    #[test]
    fn a_program_folder_that_cannot_be_written_to() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let h = homes(d.path());
        let mode = |m| fs::set_permissions(&h.program, fs::Permissions::from_mode(m)).unwrap();
        mode(0o555);
        // Whoever may do everything cannot try this.
        if !writable(&h.program) {
            assert_eq!(h.choose(&Choice::Program).unwrap_err().kind, Kind::PermissionDenied);
            assert_eq!(h.choice(), Choice::User);
            let other = Choice::Folder(d.path().join("mine"));
            h.choose(&other).unwrap();
            assert_eq!(h.choice(), other);
            assert!(h.user.join(POINTER).exists());
            // Another copy has its own choice.
            let another = Homes { program: d.path().join("stick"), ..h.clone() };
            assert_eq!(another.choice(), Choice::User);
            h.choose(&Choice::User).unwrap();
            assert_eq!(h.choice(), Choice::User);
            assert!(!h.user.join(POINTER).exists());
        }
        mode(0o755);
    }
    #[test]
    fn nonsense_changes_nothing() {
        let d = tempfile::tempdir().unwrap();
        let h = homes(d.path());
        assert!(h.choose(&Choice::Folder("somewhere".into())).is_err());
        assert!(h.choose(&Choice::Folder("".into())).is_err());
        fs::write(h.program.join(POINTER), "{ not json").unwrap();
        assert_eq!(h.choice(), Choice::User);
        assert_eq!(relative(Path::new("/a/b"), Path::new("/a/c/d")), Some("../c/d".into()));
        assert_eq!(join(Path::new("/x/b"), Path::new("../c/d")), Path::new("/x/c/d"));
    }
}
