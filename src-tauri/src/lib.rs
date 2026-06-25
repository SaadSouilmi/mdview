mod location;
mod render;
mod source;
mod ssh;

use location::Location;
use serde::Serialize;
use source::{LocalSource, Source};

/// A rendered document handed to the frontend.
#[derive(Serialize, Debug)]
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

/// Read and render a target into a `Document`. Blocking (network for remote);
/// callers run it off the UI runtime via `spawn_blocking`.
fn open_location(target: &str) -> Result<Document, String> {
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
    let text = String::from_utf8(bytes).map_err(|_| format!("{path} is not valid UTF-8 text"))?;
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

/// Open and render a target (file path or `host:path`).
#[tauri::command]
async fn open(target: String) -> Result<Document, String> {
    tokio::task::spawn_blocking(move || open_location(&target))
        .await
        .map_err(|e| e.to_string())?
}

/// Load whatever was passed on the command line at startup (or the welcome doc).
#[tauri::command]
async fn load_initial() -> Result<Document, String> {
    match cli_target() {
        Some(target) => tokio::task::spawn_blocking(move || open_location(&target))
            .await
            .map_err(|e| e.to_string())?,
        None => Ok(welcome_document()),
    }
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
            load_initial,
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
        let doc = open_location(&p.to_string_lossy()).unwrap();
        assert!(doc.html.contains("<h1>"));
        assert!(doc.html.contains("Title"));
        assert!(doc.title.ends_with(".md"));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn missing_local_file_reports_clean_error() {
        let err = open_location("/definitely/not/here/xyz.md").unwrap_err();
        assert!(err.contains("not found"), "got: {err}");
    }

    // Remote opening hits the network and is verified live against a real host
    // (see Phase 4 manual verification), not in a unit test.
}
