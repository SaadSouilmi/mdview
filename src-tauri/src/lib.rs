mod location;
mod render;
mod source;
mod ssh;
mod watch;

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use location::Location;
use serde::Serialize;
use source::{FileStat, LocalSource, Source};
use tauri::{AppHandle, Emitter};

/// Generation counter: each new open supersedes prior watchers.
static WATCH_GEN: AtomicU64 = AtomicU64::new(0);

/// A rendered document handed to the frontend.
#[derive(Serialize, Debug, Clone)]
struct Document {
    /// Rendered HTML fragment.
    html: String,
    /// Short title (file name) for the window/status line.
    title: String,
    /// Human-readable path shown in the UI.
    path: String,
}

/// Markdown shown when mdview is launched with no target.
const WELCOME: &str = include_str!("../welcome.md");

fn welcome_document() -> Document {
    Document {
        html: render::to_html(WELCOME),
        title: "mdview".to_string(),
        path: String::new(),
    }
}

/// Files larger than this require explicit confirmation before loading.
const MAX_BYTES: u64 = 5 * 1024 * 1024;

/// Read and render a target into a `Document`. Blocking (network for remote);
/// callers run it off the UI runtime via `spawn_blocking`.
///
/// `force` bypasses the large-file size cap (set after the user confirms).
fn open_location(target: &str, force: bool) -> Result<Document, String> {
    let stat = stat_target(target)?;
    if stat.is_dir {
        return Err(format!("{target} is a directory"));
    }
    if !force && stat.size > MAX_BYTES {
        // Sentinel the frontend recognizes to prompt for confirmation.
        return Err(format!("TOO_LARGE:{}", stat.size));
    }

    match Location::parse(target) {
        Location::Local(path) => {
            let path_str = path.to_string_lossy().to_string();
            let bytes = LocalSource::new()
                .read_file(&path_str)
                .map_err(|e| e.to_string())?;
            let title = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("mdview")
                .to_string();
            render_bytes(bytes, title, path_str)
        }
        Location::Remote { host, path } => {
            let src = ssh::get_or_connect(&host).map_err(|e| e.to_string())?;
            let bytes = src.read_file(&path).map_err(|e| e.to_string())?;
            let title = path
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or(&host)
                .to_string();
            render_bytes(bytes, title, format!("{host}:{path}"))
        }
    }
}

/// Decode bytes as UTF-8 text and render to a `Document`.
fn render_bytes(bytes: Vec<u8>, title: String, path: String) -> Result<Document, String> {
    let text = String::from_utf8(bytes)
        .map_err(|_| format!("{path} is not a text file (binary or non-UTF-8)"))?;
    Ok(Document {
        html: render::to_html(&text),
        title,
        path,
    })
}

/// The first non-flag CLI argument, if any (the file/dir to open).
fn cli_target() -> Option<String> {
    std::env::args().skip(1).find(|a| !a.starts_with('-'))
}

/// Render markdown text directly (kept for ad-hoc rendering/tests).
#[tauri::command]
fn render_markdown(text: &str) -> String {
    render::to_html(text)
}

/// CSS for syntax-highlighted code blocks (light + dark), injected once at load.
#[tauri::command]
fn highlight_css() -> String {
    render::highlight_css()
}

/// Open and render a target (file path or `host:path`), then watch it for edits.
#[tauri::command]
async fn open(app: AppHandle, target: String, force: bool) -> Result<Document, String> {
    let t = target.clone();
    let doc = tokio::task::spawn_blocking(move || open_location(&t, force))
        .await
        .map_err(|e| e.to_string())??;
    start_watch(app, target);
    Ok(doc)
}

/// One entry in a directory listing, with a ready-to-use child target.
#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct EntryDto {
    name: String,
    is_dir: bool,
    /// Full target string for this entry (`path` or `host:path`).
    target: String,
    is_markdown: bool,
}

fn is_markdown(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown")
}

/// Join a child name onto a unix-style remote directory path.
fn join_unix(dir: &str, name: &str) -> String {
    match dir {
        "" | "." => name.to_string(),
        d if d.ends_with('/') => format!("{d}{name}"),
        d => format!("{d}/{name}"),
    }
}

/// List a directory target's immediate children. Blocking.
fn list_target(target: &str) -> Result<Vec<EntryDto>, String> {
    match Location::parse(target) {
        Location::Local(dir) => {
            let dir_str = dir.to_string_lossy().to_string();
            let entries = LocalSource::new()
                .list_dir(&dir_str)
                .map_err(|e| e.to_string())?;
            Ok(entries
                .into_iter()
                .map(|e| {
                    let child = dir.join(&e.name).to_string_lossy().to_string();
                    EntryDto {
                        is_markdown: !e.is_dir && is_markdown(&e.name),
                        target: child,
                        name: e.name,
                        is_dir: e.is_dir,
                    }
                })
                .collect())
        }
        Location::Remote { host, path } => {
            let src = ssh::get_or_connect(&host).map_err(|e| e.to_string())?;
            let entries = src.list_dir(&path).map_err(|e| e.to_string())?;
            Ok(entries
                .into_iter()
                .map(|e| {
                    let child = join_unix(&path, &e.name);
                    EntryDto {
                        is_markdown: !e.is_dir && is_markdown(&e.name),
                        target: format!("{host}:{child}"),
                        name: e.name,
                        is_dir: e.is_dir,
                    }
                })
                .collect())
        }
    }
}

/// Stat a target (file or dir). Blocking.
fn stat_target(target: &str) -> Result<FileStat, String> {
    match Location::parse(target) {
        Location::Local(p) => LocalSource::new()
            .stat(&p.to_string_lossy())
            .map_err(|e| e.to_string()),
        Location::Remote { host, path } => ssh::get_or_connect(&host)
            .map_err(|e| e.to_string())?
            .stat(&path)
            .map_err(|e| e.to_string()),
    }
}

/// Whether a target points at a directory. Blocking.
fn target_is_dir(target: &str) -> Result<bool, String> {
    Ok(stat_target(target)?.is_dir)
}

/// Watch `target` and emit `file-changed` (with freshly rendered HTML) on edits.
/// A new call supersedes any previous watcher via the generation counter.
fn start_watch(app: AppHandle, target: String) {
    let generation = WATCH_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::Builder::new()
        .name("mdview-watch".into())
        .spawn(move || {
            // Establish the baseline; bail if we can't even stat it once.
            let mut prev = match stat_target(&target) {
                Ok(s) => s,
                Err(_) => return,
            };
            loop {
                std::thread::sleep(Duration::from_millis(watch::POLL_MS));
                if WATCH_GEN.load(Ordering::SeqCst) != generation {
                    return; // a newer file is open; stop watching this one
                }
                match stat_target(&target) {
                    Ok(cur) => {
                        if watch::changed(&prev, &cur) {
                            prev = cur;
                            // Re-render and push; ignore transient read failures.
                            // force=true: never prompt for size during live reload.
                            if let Ok(doc) = open_location(&target, true) {
                                let _ = app.emit("file-changed", doc);
                            }
                        }
                    }
                    Err(_) => { /* file briefly gone mid-write; keep watching */ }
                }
            }
        })
        .ok();
}

/// What the frontend needs at startup: a document to show and/or a tree root.
#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
struct Startup {
    document: Option<Document>,
    /// Directory target to root the file tree at, if any.
    tree_root: Option<String>,
    error: Option<String>,
}

/// Resolve the CLI target into startup state (dir -> tree, file -> document).
fn resolve_startup(target: &str) -> Startup {
    match target_is_dir(target) {
        Ok(true) => Startup {
            tree_root: Some(target.to_string()),
            ..Default::default()
        },
        Ok(false) => match open_location(target, false) {
            Ok(doc) => Startup {
                document: Some(doc),
                ..Default::default()
            },
            Err(e) => Startup {
                error: Some(e),
                ..Default::default()
            },
        },
        Err(e) => Startup {
            error: Some(e),
            ..Default::default()
        },
    }
}

/// Startup state from the CLI target (or the welcome doc when none).
#[tauri::command]
async fn startup(app: AppHandle) -> Startup {
    match cli_target() {
        Some(target) => {
            let t = target.clone();
            let s = tokio::task::spawn_blocking(move || resolve_startup(&t))
                .await
                .unwrap_or_else(|e| Startup {
                    error: Some(e.to_string()),
                    ..Default::default()
                });
            // If we opened a single file (not a tree root), watch it.
            if s.document.is_some() && s.tree_root.is_none() {
                start_watch(app, target);
            }
            s
        }
        None => Startup {
            document: Some(welcome_document()),
            ..Default::default()
        },
    }
}

/// List a directory target's entries (for lazy tree expansion).
#[tauri::command]
async fn list_dir(target: String) -> Result<Vec<EntryDto>, String> {
    tokio::task::spawn_blocking(move || list_target(&target))
        .await
        .map_err(|e| e.to_string())?
}

/// Point the live-reload watcher at `target` (used when switching buffers
/// to a file whose HTML the frontend already has cached).
#[tauri::command]
fn watch(app: AppHandle, target: String) {
    start_watch(app, target);
}

/// Exit the application (bound to `q` in the frontend, zathura-style).
#[tauri::command]
fn quit(app: tauri::AppHandle) {
    app.exit(0);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            render_markdown,
            highlight_css,
            open,
            startup,
            list_dir,
            watch,
            quit
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_and_renders_local_file() {
        let mut p = std::env::temp_dir();
        p.push(format!("mdview-open-{}.md", std::process::id()));
        std::fs::write(&p, "# Title\n\ncontent").unwrap();
        let doc = open_location(&p.to_string_lossy(), false).unwrap();
        assert!(doc.html.contains("<h1>"));
        assert!(doc.html.contains("Title"));
        assert!(doc.title.ends_with(".md"));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn missing_local_file_reports_clean_error() {
        let err = open_location("/definitely/not/here/xyz.md", false).unwrap_err();
        assert!(err.contains("not found"), "got: {err}");
    }

    #[test]
    fn oversized_file_reports_too_large_then_loads_when_forced() {
        let mut p = std::env::temp_dir();
        p.push(format!("mdview-big-{}.md", std::process::id()));
        let big = vec![b'a'; (MAX_BYTES + 1) as usize];
        std::fs::write(&p, &big).unwrap();
        let path = p.to_string_lossy().to_string();

        let err = open_location(&path, false).unwrap_err();
        assert!(err.starts_with("TOO_LARGE:"), "got: {err}");
        // Forcing past the cap loads it.
        assert!(open_location(&path, true).is_ok());
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn binary_file_reports_not_text() {
        let mut p = std::env::temp_dir();
        p.push(format!("mdview-bin-{}.md", std::process::id()));
        std::fs::write(&p, [0xff, 0xfe, 0x00, 0x01]).unwrap();
        let err = open_location(&p.to_string_lossy(), false).unwrap_err();
        assert!(err.contains("not a text file"), "got: {err}");
        let _ = std::fs::remove_file(&p);
    }

    // Remote opening hits the network and is verified live against a real host
    // (see Phase 4 manual verification), not in a unit test.

    #[test]
    fn detects_markdown_names() {
        assert!(is_markdown("readme.md"));
        assert!(is_markdown("NOTES.MD"));
        assert!(is_markdown("doc.markdown"));
        assert!(!is_markdown("script.rs"));
        assert!(!is_markdown("mdfile")); // no extension
    }

    #[test]
    fn join_unix_handles_bases() {
        assert_eq!(join_unix(".", "a.md"), "a.md");
        assert_eq!(join_unix("", "a.md"), "a.md");
        assert_eq!(join_unix("notes", "a.md"), "notes/a.md");
        assert_eq!(join_unix("notes/", "a.md"), "notes/a.md");
        assert_eq!(join_unix("/srv/notes", "a.md"), "/srv/notes/a.md");
    }

    #[test]
    fn list_target_local_builds_child_targets_and_flags_markdown() {
        let mut dir = std::env::temp_dir();
        dir.push(format!("mdview-tree-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.md"), "x").unwrap();
        std::fs::write(dir.join("b.rs"), "x").unwrap();
        std::fs::create_dir_all(dir.join("sub")).unwrap();

        let entries = list_target(&dir.to_string_lossy()).unwrap();
        // Directory first.
        assert_eq!(entries[0].name, "sub");
        assert!(entries[0].is_dir);
        // Markdown flagged, child target points inside the dir.
        let a = entries.iter().find(|e| e.name == "a.md").unwrap();
        assert!(a.is_markdown);
        assert!(a.target.ends_with("a.md"));
        let b = entries.iter().find(|e| e.name == "b.rs").unwrap();
        assert!(!b.is_markdown);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_startup_opens_dir_as_tree_root() {
        let mut dir = std::env::temp_dir();
        dir.push(format!("mdview-startup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let s = resolve_startup(&dir.to_string_lossy());
        assert!(s.tree_root.is_some());
        assert!(s.document.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_startup_renders_file_as_document() {
        let mut p = std::env::temp_dir();
        p.push(format!("mdview-startup-file-{}.md", std::process::id()));
        std::fs::write(&p, "# hi").unwrap();
        let s = resolve_startup(&p.to_string_lossy());
        assert!(s.document.is_some());
        assert!(s.tree_root.is_none());
        let _ = std::fs::remove_file(&p);
    }
}
