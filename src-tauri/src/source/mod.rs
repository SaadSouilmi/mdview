//! File access abstraction.
//!
//! The `Source` trait is the seam that makes local and remote files
//! interchangeable to the rest of the app. Phase 2 ships `LocalSource`;
//! Phase 4 adds `RemoteSource` over SFTP. Everything above this trait
//! (rendering, watching, the UI) is agnostic to where bytes come from.

use std::fmt;

mod local;
pub use local::LocalSource;

/// Metadata about a path, used by the watcher (Phase 6) and the tree (Phase 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStat {
    /// Modification time in milliseconds since the Unix epoch, if available.
    pub mtime_ms: Option<u64>,
    pub size: u64,
    pub is_dir: bool,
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

/// A place files can be read from. Implementations: `LocalSource`, `RemoteSource`.
pub trait Source {
    /// Read a file's raw bytes.
    fn read_file(&self, path: &str) -> Result<Vec<u8>, SourceError>;

    /// Fetch path metadata (used for change detection and dir/file detection).
    fn stat(&self, path: &str) -> Result<FileStat, SourceError>;

    /// List a directory's immediate entries.
    fn list_dir(&self, path: &str) -> Result<Vec<DirEntry>, SourceError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// In-memory `Source` for testing tree/listing logic without disk or network.
    struct FakeSource {
        dirs: HashMap<String, Vec<DirEntry>>,
        files: HashMap<String, Vec<u8>>,
    }

    impl Source for FakeSource {
        fn read_file(&self, path: &str) -> Result<Vec<u8>, SourceError> {
            self.files
                .get(path)
                .cloned()
                .ok_or_else(|| SourceError::NotFound(path.to_string()))
        }
        fn stat(&self, path: &str) -> Result<FileStat, SourceError> {
            if self.dirs.contains_key(path) {
                Ok(FileStat { mtime_ms: None, size: 0, is_dir: true })
            } else if let Some(b) = self.files.get(path) {
                Ok(FileStat { mtime_ms: None, size: b.len() as u64, is_dir: false })
            } else {
                Err(SourceError::NotFound(path.to_string()))
            }
        }
        fn list_dir(&self, path: &str) -> Result<Vec<DirEntry>, SourceError> {
            self.dirs
                .get(path)
                .cloned()
                .ok_or_else(|| SourceError::NotADirectory(path.to_string()))
        }
    }

    fn entry(name: &str, is_dir: bool) -> DirEntry {
        DirEntry { name: name.to_string(), is_dir }
    }

    fn fixture() -> FakeSource {
        let mut dirs = HashMap::new();
        dirs.insert(
            "/root".to_string(),
            vec![entry("sub", true), entry("a.md", false)],
        );
        dirs.insert("/root/sub".to_string(), vec![entry("deep.md", false)]);
        let mut files = HashMap::new();
        files.insert("/root/a.md".to_string(), b"# a".to_vec());
        files.insert("/root/sub/deep.md".to_string(), b"# deep".to_vec());
        FakeSource { dirs, files }
    }

    #[test]
    fn lists_only_immediate_children() {
        let src = fixture();
        // Listing /root returns exactly its direct entries — not /root/sub's.
        let top = src.list_dir("/root").unwrap();
        let names: Vec<_> = top.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["sub", "a.md"]);
        // Expanding the subdir is a separate (lazy) call.
        let sub = src.list_dir("/root/sub").unwrap();
        assert_eq!(sub.len(), 1);
        assert_eq!(sub[0].name, "deep.md");
    }

    #[test]
    fn stat_distinguishes_dir_from_file() {
        let src = fixture();
        assert!(src.stat("/root").unwrap().is_dir);
        assert!(!src.stat("/root/a.md").unwrap().is_dir);
    }

    #[test]
    fn listing_a_file_errors() {
        let src = fixture();
        assert!(matches!(
            src.list_dir("/root/a.md"),
            Err(SourceError::NotADirectory(_))
        ));
    }
}
