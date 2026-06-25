//! File access abstraction.
//!
//! The `Source` trait is the seam that makes local and remote files
//! interchangeable to the rest of the app. Phase 2 ships `LocalSource`;
//! Phase 4 adds `RemoteSource` over SFTP. Everything above this trait
//! (rendering, watching, the UI) is agnostic to where bytes come from.

use std::fmt;

mod local;
pub use local::LocalSource;

/// Metadata about a file, used by the watcher (Phase 6) and the tree (Phase 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStat {
    /// Modification time in milliseconds since the Unix epoch, if available.
    pub mtime_ms: Option<u64>,
    pub size: u64,
}

/// One entry in a directory listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    pub name: String,
    pub is_dir: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceError {
    NotFound(String),
    PermissionDenied(String),
    NotADirectory(String),
    Io(String),
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SourceError::NotFound(p) => write!(f, "not found: {p}"),
            SourceError::PermissionDenied(p) => write!(f, "permission denied: {p}"),
            SourceError::NotADirectory(p) => write!(f, "not a directory: {p}"),
            SourceError::Io(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for SourceError {}

/// A place files can be read from. Implementations: `LocalSource`, (later) `RemoteSource`.
pub trait Source {
    /// Read a file's raw bytes.
    fn read_file(&self, path: &str) -> Result<Vec<u8>, SourceError>;

    /// Fetch file metadata (used for change detection).
    fn stat(&self, path: &str) -> Result<FileStat, SourceError>;

    /// List a directory's immediate entries.
    fn list_dir(&self, path: &str) -> Result<Vec<DirEntry>, SourceError>;
}
