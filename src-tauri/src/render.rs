//! Markdown -> HTML rendering.
//!
//! Thin wrapper over `comrak` configured for GitHub-Flavored Markdown so the
//! output matches what GitHub/VSCode produce (tables, task lists, strikethrough,
//! autolinks). Phase 3 will add syntax highlighting for fenced code blocks.

use comrak::{markdown_to_html, Options};

/// Build the GFM option set. Centralized so every render path is consistent.
fn gfm_options() -> Options<'static> {
    let mut options = Options::default();
    options.extension.table = true;
    options.extension.strikethrough = true;
    options.extension.tasklist = true;
    options.extension.autolink = true;
    options.extension.footnotes = true;
    options.extension.tagfilter = true;
    // Render `\n` inside paragraphs as a single space (CommonMark default),
    // but keep hard line breaks where authors use two trailing spaces.
    options.render.unsafe_ = false;
    options
}

/// Convert markdown text to an HTML fragment.
pub fn to_html(markdown: &str) -> String {
    markdown_to_html(markdown, &gfm_options())
}

#[cfg(test)]
mod tests {
    use super::to_html;

    #[test]
    fn renders_heading() {
        let html = to_html("# Hello");
        assert!(html.contains("<h1>"), "expected an h1, got: {html}");
        assert!(html.contains("Hello"));
    }

    #[test]
    fn renders_gfm_table() {
        let md = "| a | b |\n|---|---|\n| 1 | 2 |";
        let html = to_html(md);
        assert!(html.contains("<table>"), "expected a table, got: {html}");
    }

    #[test]
    fn renders_tasklist() {
        let html = to_html("- [x] done\n- [ ] todo");
        assert!(
            html.contains("type=\"checkbox\""),
            "expected checkboxes, got: {html}"
        );
    }

    #[test]
    fn renders_strikethrough() {
        let html = to_html("~~gone~~");
        assert!(html.contains("<del>"), "expected <del>, got: {html}");
    }

    #[test]
    fn empty_input_is_empty_output() {
        assert_eq!(to_html("").trim(), "");
    }
}
