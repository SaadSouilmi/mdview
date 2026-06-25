//! Local-disk implementation of `Source` (via `std::fs`).

use std::fs;
use std::io;
use std::time::UNIX_EPOCH;

use super::{DirEntry, FileStat, Source, SourceError};

pub struct LocalSource;

impl LocalSource {
    pub fn new() -> Self {
        LocalSource
    }
}

impl Default for LocalSource {
    fn default() -> Self {
        Self::new()
    }
}

/// Map a `std::io::Error` to a `SourceError`, attaching the path for context.
fn map_err(path: &str, err: io::Error) -> SourceError {
    match err.kind() {
        io::ErrorKind::NotFound => SourceError::NotFound(path.to_string()),
        io::ErrorKind::PermissionDenied => SourceError::PermissionDenied(path.to_string()),
        io::ErrorKind::NotADirectory => SourceError::NotADirectory(path.to_string()),
        _ => SourceError::Io(format!("{path}: {err}")),
    }
}

impl Source for LocalSource {
    fn read_file(&self, path: &str) -> Result<Vec<u8>, SourceError> {
        fs::read(path).map_err(|e| map_err(path, e))
    }

    fn stat(&self, path: &str) -> Result<FileStat, SourceError> {
        let meta = fs::metadata(path).map_err(|e| map_err(path, e))?;
        let mtime_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64);
        Ok(FileStat {
            mtime_ms,
            size: meta.len(),
            is_dir: meta.is_dir(),
        })
    }

    fn list_dir(&self, path: &str) -> Result<Vec<DirEntry>, SourceError> {
        let read = fs::read_dir(path).map_err(|e| map_err(path, e))?;
        let mut entries = Vec::new();
        for item in read {
            let item = item.map_err(|e| map_err(path, e))?;
            let name = item.file_name().to_string_lossy().to_string();
            let is_dir = item.file_type().map(|t| t.is_dir()).unwrap_or(false);
            entries.push(DirEntry { name, is_dir });
        }
        // Directories first, then alphabetical — stable for the tree UI.
        entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.cmp(&b.name)));
        Ok(entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    /// A self-cleaning temp directory unique to each test (no external crates).
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let mut p = std::env::temp_dir();
            p.push(format!("mdview-test-{}-{}", tag, std::process::id()));
            fs::create_dir_all(&p).unwrap();
            TempDir(p)
        }
        fn path(&self) -> &PathBuf {
            &self.0
        }
        fn file(&self, name: &str, contents: &str) -> String {
            let f = self.0.join(name);
            fs::write(&f, contents).unwrap();
            f.to_string_lossy().to_string()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn reads_file_contents() {
        let tmp = TempDir::new("read");
        let path = tmp.file("a.md", "# hi\n");
        let bytes = LocalSource::new().read_file(&path).unwrap();
        assert_eq!(bytes, b"# hi\n");
    }

    #[test]
    fn missing_file_is_not_found() {
        let tmp = TempDir::new("missing");
        let path = tmp.path().join("nope.md").to_string_lossy().to_string();
        let err = LocalSource::new().read_file(&path).unwrap_err();
        assert!(matches!(err, SourceError::NotFound(_)), "got {err:?}");
    }

    #[test]
    fn stat_reports_size() {
        let tmp = TempDir::new("stat");
        let path = tmp.file("b.md", "hello");
        let stat = LocalSource::new().stat(&path).unwrap();
        assert_eq!(stat.size, 5);
    }

    #[test]
    fn list_dir_on_a_file_is_not_a_directory() {
        let tmp = TempDir::new("notdir");
        let path = tmp.file("f.md", "x");
        let err = LocalSource::new().list_dir(&path).unwrap_err();
        assert!(matches!(err, SourceError::NotADirectory(_)), "got {err:?}");
    }

    #[test]
    fn list_dir_sorts_dirs_first() {
        let tmp = TempDir::new("list");
        tmp.file("z.md", "x");
        tmp.file("a.md", "x");
        fs::create_dir_all(tmp.path().join("sub")).unwrap();
        let entries = LocalSource::new()
            .list_dir(&tmp.path().to_string_lossy())
            .unwrap();
        assert_eq!(entries[0].name, "sub");
        assert!(entries[0].is_dir);
        // Files follow, alphabetically.
        let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["sub", "a.md", "z.md"]);
    }
}
