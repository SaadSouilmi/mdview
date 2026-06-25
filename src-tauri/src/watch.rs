//! Change detection for live reload.
//!
//! The watcher polls a target's `stat` on an interval and fires when it moves.
//! Polling over the `Source` seam works identically for local and remote, and
//! is deterministically testable. (Push-based `notify`/`inotifywait` upgrades
//! are a future optimization; the event contract stays the same regardless.)

use crate::source::FileStat;

/// Default poll interval. One cheap `stat` per tick; coarse enough to coalesce
/// an editor's truncate-then-write burst into a single re-render.
pub const POLL_MS: u64 = 500;

/// Whether the file changed between two stats (mtime or size moved).
pub fn changed(prev: &FileStat, cur: &FileStat) -> bool {
    prev.mtime_ms != cur.mtime_ms || prev.size != cur.size
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stat(mtime: Option<u64>, size: u64) -> FileStat {
        FileStat { mtime_ms: mtime, size, is_dir: false }
    }

    #[test]
    fn unchanged_when_identical() {
        assert!(!changed(&stat(Some(100), 10), &stat(Some(100), 10)));
    }

    #[test]
    fn changed_on_mtime_move() {
        assert!(changed(&stat(Some(100), 10), &stat(Some(200), 10)));
    }

    #[test]
    fn changed_on_size_move() {
        // Same mtime (coarse fs clock) but different size still counts.
        assert!(changed(&stat(Some(100), 10), &stat(Some(100), 12)));
    }
}
