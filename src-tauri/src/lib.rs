mod location;
mod render;
mod source;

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

/// Read and render a target into a `Document`.
fn open_location(target: &str) -> Result<Document, String> {
    match Location::parse(target) {
        Location::Local(path) => {
            let path_str = path.to_string_lossy().to_string();
            let bytes = LocalSource::new()
                .read_file(&path_str)
                .map_err(|e| e.to_string())?;
            let text = String::from_utf8(bytes)
                .map_err(|_| format!("{path_str} is not valid UTF-8 text"))?;
            let title = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("mdview")
                .to_string();
            Ok(Document {
                html: render::to_html(&text),
                title,
                path: path_str,
            })
        }
        Location::Remote { host, .. } => Err(format!(
            "remote files ({host}:…) aren't supported yet — coming in Phase 4"
        )),
    }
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
fn open(target: &str) -> Result<Document, String> {
    open_location(target)
}

/// Load whatever was passed on the command line at startup (or the welcome doc).
#[tauri::command]
fn load_initial() -> Result<Document, String> {
    match cli_target() {
        Some(target) => open_location(&target),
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

    #[test]
    fn remote_target_reports_not_yet_supported() {
        let err = open_location("server:notes/readme.md").unwrap_err();
        assert!(err.contains("Phase 4"), "got: {err}");
    }
}
