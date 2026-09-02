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

/// A document handed to the frontend: either rendered markdown HTML, or a PDF
/// delivered as base64 for the frontend to render with PDF.js.
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
struct Document {
    /// "markdown" or "pdf".
    kind: String,
    /// Rendered HTML fragment (markdown only; empty for PDFs).
    html: String,
    /// Base64-encoded file bytes (PDFs only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pdf_base64: Option<String>,
    /// Short title (file name) for the window/status line.
    title: String,
    /// Human-readable path shown in the UI.
    path: String,
}

impl Document {
    fn markdown(html: String, title: String, path: String) -> Self {
        Document { kind: "markdown".into(), html, pdf_base64: None, title, path }
    }
    fn pdf(base64: String, title: String, path: String) -> Self {
        Document { kind: "pdf".into(), html: String::new(), pdf_base64: Some(base64), title, path }
    }
}

/// Markdown shown when mdview is launched with no target.
const WELCOME: &str = include_str!("../welcome.md");

fn welcome_document() -> Document {
    Document::markdown(render::to_html(WELCOME), "mdview".to_string(), String::new())
}

fn is_pdf(name: &str) -> bool {
    name.to_lowercase().ends_with(".pdf")
}

fn is_url(target: &str) -> bool {
    target.starts_with("http://") || target.starts_with("https://")
}

/// What kind of thing an http(s) resource is, for deciding tab vs browser.
#[derive(Debug, PartialEq, Eq)]
enum WebKind {
    Pdf,
    Markdown,
    Text,
    NotDocument,
}

/// Classify a fetched web resource from its content-type and URL.
fn classify_web(content_type: &str, url: &str) -> WebKind {
    let ct = content_type.to_lowercase();
    let path = url.split(['?', '#']).next().unwrap_or(url).to_lowercase();
    if ct.contains("pdf") || path.ends_with(".pdf") {
        WebKind::Pdf
    } else if ct.contains("html") {
        WebKind::NotDocument
    } else if path.ends_with(".md") || path.ends_with(".markdown") || ct.contains("markdown") {
        WebKind::Markdown
    } else if ct.starts_with("text/") || path.ends_with(".txt") {
        WebKind::Text
    } else {
        WebKind::NotDocument
    }
}

/// Fetch an http(s) URL and render it if it's a document mdview understands.
/// Returns Err("NOT_A_DOCUMENT") for web pages so the caller opens the browser.
fn open_url(url: &str) -> Result<Document, String> {
    use std::io::Read;

    let resp = ureq::get(url).call().map_err(|e| e.to_string())?;
    let content_type = resp.header("content-type").unwrap_or("").to_string();
    let mut bytes = Vec::new();
    resp.into_reader()
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;

    let title = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .rsplit('/')
        .find(|s| !s.is_empty())
        .unwrap_or(url)
        .to_string();

    match classify_web(&content_type, url) {
        WebKind::Pdf => Ok(Document::pdf(base64_encode(&bytes), title, url.to_string())),
        WebKind::NotDocument => Err("NOT_A_DOCUMENT".to_string()),
        WebKind::Markdown => {
            let text = decode(bytes, url).map_err(|_| "NOT_A_DOCUMENT".to_string())?;
            // Don't inline images from the web; external URLs load in the webview.
            Ok(Document::markdown(
                render::to_html_with_images(&text, |_| None),
                title,
                url.to_string(),
            ))
        }
        WebKind::Text => {
            let text = decode(bytes, url).map_err(|_| "NOT_A_DOCUMENT".to_string())?;
            Ok(Document::markdown(render::to_raw(&text), title, url.to_string()))
        }
    }
}

fn base64_encode(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// Files larger than this require explicit confirmation before loading.
const MAX_BYTES: u64 = 5 * 1024 * 1024;

/// Read and render a target into a `Document`. Blocking (network for remote);
/// callers run it off the UI runtime via `spawn_blocking`.
///
/// `force` bypasses the large-file size cap (set after the user confirms).
fn open_location(target: &str, force: bool) -> Result<Document, String> {
    if is_url(target) {
        return open_url(target);
    }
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
            if is_pdf(&path_str) {
                return Ok(Document::pdf(base64_encode(&bytes), title, path_str));
            }
            let text = decode(bytes, &path_str)?;
            let html = if is_markdown(&path_str) {
                // Resolve images relative to the file's own directory.
                let base = std::path::Path::new(&path_str)
                    .parent()
                    .map(|p| p.to_path_buf())
                    .unwrap_or_default();
                let src = LocalSource::new();
                render::to_html_with_images(&text, |url| {
                    let joined = base.join(url);
                    inline_image(url, &src, &joined.to_string_lossy())
                })
            } else {
                render::to_raw(&text)
            };
            Ok(Document::markdown(html, title, path_str))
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
            let display = format!("{host}:{path}");
            if is_pdf(&path) {
                return Ok(Document::pdf(base64_encode(&bytes), title, display));
            }
            let text = decode(bytes, &display)?;
            let html = if is_markdown(&path) {
                // Resolve images relative to the remote file's directory.
                let base = path
                    .rsplit_once('/')
                    .map(|(dir, _)| dir.to_string())
                    .unwrap_or_default();
                render::to_html_with_images(&text, |url| {
                    let joined = join_unix(&base, url);
                    inline_image(url, src.as_ref(), &joined)
                })
            } else {
                render::to_raw(&text)
            };
            Ok(Document::markdown(html, title, display))
        }
    }
}

/// Decode bytes as UTF-8 text, with a clean message for binary files.
fn decode(bytes: Vec<u8>, path: &str) -> Result<String, String> {
    String::from_utf8(bytes)
        .map_err(|_| format!("{path} is not a text file (binary or non-UTF-8)"))
}

/// Largest image inlined as a data URI (keeps the HTML payload sane).
const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;

/// MIME type for image extensions comrak permits as `data:` URIs in safe mode.
fn image_mime(url: &str) -> Option<&'static str> {
    let lower = url.split(['?', '#']).next().unwrap_or(url).to_lowercase();
    if lower.ends_with(".png") {
        Some("image/png")
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        Some("image/jpeg")
    } else if lower.ends_with(".gif") {
        Some("image/gif")
    } else if lower.ends_with(".webp") {
        Some("image/webp")
    } else {
        None
    }
}

/// Read an image referenced by markdown through `source` and return a `data:`
/// URI, or `None` to leave the original URL (external URLs, unsupported types,
/// unreadable or oversized files).
fn inline_image(original_url: &str, source: &dyn Source, resolved_path: &str) -> Option<String> {
    // Leave external/absolute-scheme and already-inlined URLs alone.
    if original_url.contains("://") || original_url.starts_with("data:") {
        return None;
    }
    let mime = image_mime(original_url)?;
    let bytes = source.read_file(resolved_path).ok()?;
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
        return None;
    }
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Some(format!("data:{mime};base64,{b64}"))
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
    // URLs aren't on a local/remote filesystem, so there's nothing to watch.
    if !is_url(&target) {
        start_watch(app, target);
    }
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

/// Read a target's raw bytes plus its file name. Blocking.
fn read_target_bytes(target: &str) -> Result<(Vec<u8>, String), String> {
    match Location::parse(target) {
        Location::Local(p) => {
            let bytes = LocalSource::new()
                .read_file(&p.to_string_lossy())
                .map_err(|e| e.to_string())?;
            let name = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("download")
                .to_string();
            Ok((bytes, name))
        }
        Location::Remote { host, path } => {
            let bytes = ssh::get_or_connect(&host)
                .map_err(|e| e.to_string())?
                .read_file(&path)
                .map_err(|e| e.to_string())?;
            let name = path
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or("download")
                .to_string();
            Ok((bytes, name))
        }
    }
}

/// Expand a leading `~` to the user's home directory.
fn expand_tilde(path: &str) -> std::path::PathBuf {
    if path == "~" {
        return dirs::home_dir().unwrap_or_default();
    }
    if let Some(rest) = path.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    }
    std::path::PathBuf::from(path)
}

/// Resolve a save destination: a directory (or trailing `/`) gets `file_name`
/// appended; anything else is treated as the full target path.
fn resolve_dest(dest: &str, file_name: &str) -> std::path::PathBuf {
    let expanded = expand_tilde(dest);
    if dest.ends_with('/') || expanded.is_dir() {
        expanded.join(file_name)
    } else {
        expanded
    }
}

/// Save a target's bytes to a local path (scp-style download for remote files).
fn download_target(target: &str, dest: &str) -> Result<String, String> {
    let (bytes, file_name) = read_target_bytes(target)?;
    let dest_path = resolve_dest(dest, &file_name);
    if let Some(parent) = dest_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    std::fs::write(&dest_path, &bytes)
        .map_err(|e| format!("cannot write {}: {e}", dest_path.display()))?;
    Ok(dest_path.to_string_lossy().to_string())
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
    // A URL on the command line opens as a document (no tree, no stat).
    if is_url(target) {
        return match open_location(target, false) {
            Ok(doc) => Startup {
                document: Some(doc),
                ..Default::default()
            },
            Err(e) => Startup {
                error: Some(e),
                ..Default::default()
            },
        };
    }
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

/// Open a URL in the user's default browser (for external links in documents).
#[tauri::command]
fn open_external(app: AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_url(url, None::<String>)
        .map_err(|e| e.to_string())
}

/// Save a target (local or remote) to a local path; returns the saved path.
#[tauri::command]
async fn download(target: String, dest: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || download_target(&target, &dest))
        .await
        .map_err(|e| e.to_string())?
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
            download,
            open_external,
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
    fn local_image_is_inlined_as_data_uri() {
        let mut dir = std::env::temp_dir();
        dir.push(format!("mdview-img-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("pic.png"), [1u8, 2, 3, 4]).unwrap();
        std::fs::write(dir.join("doc.md"), "# hi\n\n![a picture](pic.png)\n").unwrap();

        let doc = open_location(&dir.join("doc.md").to_string_lossy(), false).unwrap();
        assert!(
            doc.html.contains("data:image/png;base64,"),
            "image not inlined: {}",
            doc.html
        );
        // External images are left untouched.
        std::fs::write(
            dir.join("ext.md"),
            "![x](https://example.com/p.png)\n",
        )
        .unwrap();
        let doc2 = open_location(&dir.join("ext.md").to_string_lossy(), false).unwrap();
        assert!(doc2.html.contains("https://example.com/p.png"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pdf_target_returns_base64_pdf_document() {
        let mut p = std::env::temp_dir();
        p.push(format!("mdview-pdf-{}.pdf", std::process::id()));
        // Content need not be a real PDF; open_location keys off the extension.
        std::fs::write(&p, b"%PDF-1.4 fake bytes").unwrap();
        let doc = open_location(&p.to_string_lossy(), false).unwrap();
        assert_eq!(doc.kind, "pdf");
        assert!(doc.pdf_base64.is_some());
        assert!(doc.html.is_empty());
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn classify_web_picks_document_vs_page() {
        use WebKind::*;
        assert_eq!(classify_web("text/html; charset=utf-8", "https://x.com"), NotDocument);
        assert_eq!(classify_web("text/markdown", "https://x/readme"), Markdown);
        assert_eq!(classify_web("", "https://x/readme.md"), Markdown);
        assert_eq!(classify_web("application/pdf", "https://x/doc"), Pdf);
        assert_eq!(classify_web("", "https://x/doc.pdf"), Pdf);
        assert_eq!(classify_web("text/plain", "https://x/notes.txt"), Text);
        assert_eq!(classify_web("text/plain", "https://x/data"), Text);
        assert_eq!(classify_web("", "https://x/page"), NotDocument);
        // Query strings don't fool the extension check.
        assert_eq!(classify_web("", "https://x/a.md?v=2"), Markdown);
    }

    #[test]
    #[ignore] // needs network; run with: cargo test -- --ignored
    fn open_url_fetches_a_real_markdown_file() {
        let doc = open_url("https://raw.githubusercontent.com/rust-lang/rust/master/README.md")
            .expect("fetch should succeed");
        assert_eq!(doc.kind, "markdown");
        assert!(doc.html.len() > 100, "expected rendered content");
    }

    #[test]
    fn is_url_detects_http() {
        assert!(is_url("https://example.com/a.md"));
        assert!(is_url("http://example.com"));
        assert!(!is_url("host:notes/a.md"));
        assert!(!is_url("./local.md"));
    }

    #[test]
    fn download_writes_bytes_to_dest_dir() {
        let mut dir = std::env::temp_dir();
        dir.push(format!("mdview-dl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("note.md");
        std::fs::write(&src, b"hello download").unwrap();
        let dest_dir = dir.join("out");
        std::fs::create_dir_all(&dest_dir).unwrap();

        // Dest is a directory -> file name appended.
        let saved = download_target(
            &src.to_string_lossy(),
            &format!("{}/", dest_dir.to_string_lossy()),
        )
        .unwrap();
        assert!(saved.ends_with("note.md"), "saved to {saved}");
        assert_eq!(std::fs::read(&saved).unwrap(), b"hello download");

        // Dest is a full file path -> used as-is.
        let explicit = dest_dir.join("renamed.md").to_string_lossy().to_string();
        let saved2 = download_target(&src.to_string_lossy(), &explicit).unwrap();
        assert_eq!(saved2, explicit);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_dest_appends_filename_for_trailing_slash() {
        let p = resolve_dest("/tmp/somewhere/", "f.pdf");
        assert!(p.ends_with("f.pdf"));
        assert_eq!(resolve_dest("/tmp/exact.pdf", "f.pdf").to_string_lossy(), "/tmp/exact.pdf");
    }

    #[test]
    fn non_markdown_text_file_shows_raw() {
        let mut p = std::env::temp_dir();
        p.push(format!("mdview-raw-{}.txt", std::process::id()));
        std::fs::write(&p, "# not a heading\njust text").unwrap();
        let doc = open_location(&p.to_string_lossy(), false).unwrap();
        assert_eq!(doc.kind, "markdown"); // still HTML the frontend injects
        assert!(doc.html.contains("raw-text"), "expected raw pre: {}", doc.html);
        assert!(!doc.html.contains("<h1>"), "should not render markdown");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn markdown_document_has_markdown_kind() {
        let mut p = std::env::temp_dir();
        p.push(format!("mdview-kind-{}.md", std::process::id()));
        std::fs::write(&p, "# hi").unwrap();
        let doc = open_location(&p.to_string_lossy(), false).unwrap();
        assert_eq!(doc.kind, "markdown");
        assert!(doc.pdf_base64.is_none());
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
