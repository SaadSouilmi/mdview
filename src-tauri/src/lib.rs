mod render;

/// Render markdown text to an HTML fragment (GitHub-Flavored Markdown).
///
/// Phase 1: this is the whole pipeline in miniature — the frontend hands us
/// markdown text, we return HTML. Later phases will feed it bytes read from a
/// `Source` (local disk or remote SFTP) instead of a hardcoded frontend string.
#[tauri::command]
fn render_markdown(text: &str) -> String {
    render::to_html(text)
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
        .invoke_handler(tauri::generate_handler![render_markdown, quit])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
