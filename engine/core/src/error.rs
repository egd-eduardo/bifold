use serde::{Deserialize, Serialize};
use crate::t;
use std::{fmt, io, path::Path};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    NotFound,
    PermissionDenied,
    AlreadyExists,
    Cancelled,
    PasswordRequired,
    WrongPassword,
    Unsupported,
    /// Refused because carrying on could harm the user's data or system.
    Unsafe,
    /// An archive that unpacks to far more than its size; allowed when asked for.
    Expands,
    Corrupt,
    NoSpace,
    Invalid,
    Io,
}

/// An error a person can act on: what went wrong and which path it concerns.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Error {
    pub kind: Kind,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Refused by the system for want of rights that an administrator has.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub admin: bool,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(kind: Kind, message: impl Into<String>) -> Self {
        Self { kind, message: crate::i18n::tr(&message.into()).into(), path: None, admin: false }
    }
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(Kind::Invalid, message)
    }
    pub fn cancelled() -> Self {
        Self::new(Kind::Cancelled, "Cancelled")
    }
    pub fn at(mut self, path: impl AsRef<Path>) -> Self {
        self.path.get_or_insert_with(|| path.as_ref().to_string_lossy().into_owned());
        self
    }
    pub fn is_cancelled(&self) -> bool {
        self.kind == Kind::Cancelled
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.path {
            Some(p) => write!(f, "{} ({p})", self.message),
            None => f.write_str(&self.message),
        }
    }
}
impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        // Our own errors travel through `io::Read` adapters; unwrap them again.
        if let Some(inner) = e.get_ref().and_then(|i| i.downcast_ref::<Error>()) {
            return inner.clone();
        }
        let (kind, message) = match e.kind() {
            io::ErrorKind::NotFound => (Kind::NotFound, t!("The item no longer exists")),
            io::ErrorKind::PermissionDenied => (Kind::PermissionDenied, t!("Permission denied")),
            io::ErrorKind::AlreadyExists => (Kind::AlreadyExists, t!("An item with this name already exists")),
            io::ErrorKind::StorageFull => (Kind::NoSpace, t!("There is not enough free space")),
            io::ErrorKind::ReadOnlyFilesystem => (Kind::PermissionDenied, t!("The volume is read-only")),
            io::ErrorKind::FileTooLarge => (Kind::NoSpace, t!("The file is too large for the destination file system")),
            io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof => (Kind::Corrupt, t!("The data is damaged: {}", e)),
            // Sharing and lock violations
            _ if cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)) => (Kind::Io, t!("Another program is using this file")),
            _ => (Kind::Io, e.to_string()),
        };
        Self { admin: crate::platform::admin_could(&e), ..Self::new(kind, message) }
    }
}
impl From<Error> for io::Error {
    fn from(e: Error) -> Self {
        io::Error::other(e)
    }
}
impl From<regex::Error> for Error {
    fn from(e: regex::Error) -> Self {
        Self::invalid(t!("Invalid regular expression: {}", e))
    }
}

/// Attach a path to any error on its way up.
pub trait At<T> {
    fn at(self, path: impl AsRef<Path>) -> Result<T>;
}
impl<T, E: Into<Error>> At<T> for std::result::Result<T, E> {
    fn at(self, path: impl AsRef<Path>) -> Result<T> {
        self.map_err(|e| e.into().at(path))
    }
}
