//! Parsing of open targets into a `Location`.
//!
//! mdview accepts targets the way `scp` does:
//!   - `readme.md`, `./notes/readme.md`, `/abs/path.md`  -> Local
//!   - `host:notes/readme.md`, `host:/abs/path.md`        -> Remote
//!
//! The `host` part is an alias resolved later from `~/.ssh/config`.

use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    Local(PathBuf),
    Remote { host: String, path: String },
}

impl Location {
    /// Parse a target string. The rule mirrors scp: a target is Remote when it
    /// contains a `:` whose left side is a non-empty host that contains no `/`
    /// and the whole target does not begin with `/`, `.`, `~`, or `-`.
    pub fn parse(input: &str) -> Location {
        let trimmed = input.trim();

        // Explicitly local prefixes never count as remote, even with a colon.
        let local_prefix = trimmed.starts_with('/')
            || trimmed.starts_with('.')
            || trimmed.starts_with('~')
            || trimmed.starts_with('-');

        if !local_prefix {
            if let Some(colon) = trimmed.find(':') {
                let (host, rest) = trimmed.split_at(colon);
                let path = &rest[1..]; // drop the ':'
                if !host.is_empty() && !host.contains('/') {
                    // `host:` with empty path means the remote home directory.
                    let path = if path.is_empty() { ".".to_string() } else { path.to_string() };
                    return Location::Remote {
                        host: host.to_string(),
                        path,
                    };
                }
            }
        }

        Location::Local(PathBuf::from(trimmed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote(host: &str, path: &str) -> Location {
        Location::Remote {
            host: host.to_string(),
            path: path.to_string(),
        }
    }

    #[test]
    fn bare_filename_is_local() {
        assert_eq!(Location::parse("readme.md"), Location::Local("readme.md".into()));
    }

    #[test]
    fn relative_path_is_local() {
        assert_eq!(Location::parse("./notes/readme.md"), Location::Local("./notes/readme.md".into()));
    }

    #[test]
    fn absolute_path_is_local() {
        assert_eq!(Location::parse("/var/notes/readme.md"), Location::Local("/var/notes/readme.md".into()));
    }

    #[test]
    fn tilde_path_is_local() {
        assert_eq!(Location::parse("~/notes/readme.md"), Location::Local("~/notes/readme.md".into()));
    }

    #[test]
    fn host_with_relative_path_is_remote() {
        assert_eq!(Location::parse("myhost:notes/readme.md"), remote("myhost", "notes/readme.md"));
    }

    #[test]
    fn host_with_absolute_path_is_remote() {
        assert_eq!(Location::parse("myhost:/srv/readme.md"), remote("myhost", "/srv/readme.md"));
    }

    #[test]
    fn host_with_empty_path_defaults_to_home() {
        assert_eq!(Location::parse("myhost:"), remote("myhost", "."));
    }

    #[test]
    fn path_with_slash_before_colon_is_local() {
        // `dir/weird:name.md` — the colon is inside a path segment, not a host sep.
        assert_eq!(
            Location::parse("dir/weird:name.md"),
            Location::Local("dir/weird:name.md".into())
        );
    }

    #[test]
    fn whitespace_is_trimmed() {
        assert_eq!(Location::parse("  readme.md  "), Location::Local("readme.md".into()));
    }

    // The four launch modes route correctly (dir-vs-file is decided at runtime).
    #[test]
    fn launch_modes_route_correctly() {
        // 1. local file
        assert_eq!(Location::parse("notes.md"), Location::Local("notes.md".into()));
        // 2. remote file
        assert_eq!(Location::parse("host:notes.md"), remote("host", "notes.md"));
        // 3. remote dir (trailing slash preserved in path)
        assert_eq!(Location::parse("host:notes/"), remote("host", "notes/"));
        // 4. local dir
        assert_eq!(Location::parse("./docs/"), Location::Local("./docs/".into()));
    }
}
