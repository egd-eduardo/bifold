use serde::{Deserialize, Serialize};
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
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(kind: Kind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into(), path: None }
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
            io::ErrorKind::NotFound => (Kind::NotFound, "The item no longer exists".into()),
            io::ErrorKind::PermissionDenied => (Kind::PermissionDenied, "Permission denied".into()),
            io::ErrorKind::AlreadyExists => (Kind::AlreadyExists, "An item with this name already exists".into()),
            io::ErrorKind::StorageFull => (Kind::NoSpace, "There is not enough free space".into()),
            io::ErrorKind::ReadOnlyFilesystem => (Kind::PermissionDenied, "The volume is read-only".into()),
            io::ErrorKind::FileTooLarge => (Kind::NoSpace, "The file is too large for the destination file system".into()),
            io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof => (Kind::Corrupt, format!("The data is damaged: {e}")),
            // Sharing and lock violations
            _ if cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)) => (Kind::Io, "Another program is using this file".into()),
            _ => (Kind::Io, e.to_string()),
        };
        Self::new(kind, message)
    }
}
impl From<Error> for io::Error {
    fn from(e: Error) -> Self {
        io::Error::other(e)
    }
}
impl From<regex::Error> for Error {
    fn from(e: regex::Error) -> Self {
        Self::invalid(format!("Invalid regular expression: {e}"))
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
