//! Markdown -> HTML rendering.
//!
//! Thin wrapper over `comrak` configured for GitHub-Flavored Markdown so the
//! output matches what GitHub/VSCode produce (tables, task lists, strikethrough,
//! autolinks), with fenced code blocks syntax-highlighted by `syntect`.
//!
//! Highlighting uses *class-based* output (`SyntectAdapter` in `.css()` mode):
//! code spans get CSS classes rather than baked-in colors, so the matching
//! palette can follow the OS light/dark theme via `highlight_css()`.

use comrak::nodes::NodeValue;
use comrak::plugins::syntect::SyntectAdapterBuilder;
use comrak::{format_html_with_plugins, parse_document, Arena, Options, Plugins};
use syntect::highlighting::ThemeSet;
use syntect::html::{css_for_theme_with_class_style, ClassStyle};

// VSCode-ish syntect themes from the default set.
const LIGHT_THEME: &str = "InspiredGitHub";
const DARK_THEME: &str = "base16-ocean.dark";

/// Build the GFM option set. Centralized so every render path is consistent.
fn gfm_options() -> Options<'static> {
    let mut options = Options::default();
    options.extension.table = true;
    options.extension.strikethrough = true;
    options.extension.tasklist = true;
    options.extension.autolink = true;
    options.extension.footnotes = true;
    options.extension.tagfilter = true;
    // Math: `$...$` / `$$...$$` -> <span data-math-style>, rendered by KaTeX
    // in the frontend.
    options.extension.math_dollars = true;
    // GitHub-style heading ids so in-page `#anchor` links resolve.
    options.extension.header_ids = Some(String::new());
    options.render.unsafe_ = false;
    options
}

/// Convert markdown text to an HTML fragment with highlighted code blocks.
pub fn to_html(markdown: &str) -> String {
    to_html_with_images(markdown, |_| None)
}

/// Like [`to_html`], but each image URL is passed to `resolve`; if it returns
/// `Some(new_url)` (e.g. a `data:` URI read through a `Source`), the image src
/// is rewritten. Returning `None` leaves the original URL untouched (used for
/// external `https://` images, which the webview loads directly).
pub fn to_html_with_images(
    markdown: &str,
    mut resolve: impl FnMut(&str) -> Option<String>,
) -> String {
    let arena = Arena::new();
    let options = gfm_options();
    let root = parse_document(&arena, markdown, &options);

    for node in root.descendants() {
        let mut data = node.data.borrow_mut();
        if let NodeValue::Image(ref mut link) = data.value {
            if let Some(new_url) = resolve(&link.url) {
                link.url = new_url;
            }
        }
    }

    let adapter = SyntectAdapterBuilder::new().css().build();
    let mut plugins = Plugins::default();
    plugins.render.codefence_syntax_highlighter = Some(&adapter);
    let mut out = Vec::new();
    format_html_with_plugins(root, &options, &mut out, &plugins).expect("format html");
    String::from_utf8(out).unwrap_or_default()
}

/// Render plain text verbatim (HTML-escaped, in a `<pre>`), for non-markdown
/// files. No markdown interpretation, no syntax highlighting — just the text.
pub fn to_raw(text: &str) -> String {
    let escaped = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!("<pre class=\"raw-text\">{escaped}</pre>")
}

/// The CSS that colors the highlighted code classes, light + dark.
///
/// Generated from syntect themes once and injected by the frontend. The dark
/// rules are wrapped in a `prefers-color-scheme` block so they override the
/// light defaults only in dark mode.
pub fn highlight_css() -> String {
    let ts = ThemeSet::load_defaults();
    let light = ts
        .themes
        .get(LIGHT_THEME)
        .and_then(|t| css_for_theme_with_class_style(t, ClassStyle::Spaced).ok())
        .unwrap_or_default();
    let dark = ts
        .themes
        .get(DARK_THEME)
        .and_then(|t| css_for_theme_with_class_style(t, ClassStyle::Spaced).ok())
        .unwrap_or_default();
    format!("{light}\n@media (prefers-color-scheme: dark) {{\n{dark}\n}}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_heading() {
        let html = to_html("# Hello");
        assert!(html.contains("<h1>"), "expected an h1, got: {html}");
        assert!(html.contains("Hello"));
    }

    #[test]
    fn headings_get_ids_for_anchor_links() {
        let html = to_html("## My Section");
        assert!(
            html.contains("id=\"my-section\""),
            "expected a slug id, got: {html}"
        );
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

    #[test]
    fn raw_text_is_verbatim_and_escaped() {
        let html = to_raw("# not a heading\n<b>literal</b>");
        assert!(html.contains("<pre class=\"raw-text\">"));
        // Markdown is NOT interpreted...
        assert!(!html.contains("<h1>"), "raw should not render markdown: {html}");
        assert!(html.contains("# not a heading"));
        // ...and HTML is escaped, not injected.
        assert!(html.contains("&lt;b&gt;literal&lt;/b&gt;"), "got: {html}");
    }

    #[test]
    fn inline_math_gets_math_style_span() {
        let html = to_html("Euler: $e^{i\\pi}+1=0$ is neat.");
        assert!(
            html.contains("data-math-style=\"inline\""),
            "expected inline math span, got: {html}"
        );
    }

    #[test]
    fn display_math_gets_display_style() {
        let html = to_html("$$\\int_0^1 x\\,dx = \\tfrac12$$");
        assert!(
            html.contains("data-math-style=\"display\""),
            "expected display math, got: {html}"
        );
    }

    #[test]
    fn code_fence_is_highlighted_with_classes() {
        let html = to_html("```rust\nfn main() {}\n```");
        // Class-based highlighting wraps tokens in classed spans inside <pre>.
        assert!(html.contains("<pre"), "expected a <pre>, got: {html}");
        assert!(
            html.contains("class=\"source rust\"") || html.contains("<span"),
            "expected highlighted spans, got: {html}"
        );
    }

    #[test]
    fn inlines_resolved_image_as_data_uri() {
        // A png data URI must survive comrak's safe-mode URL filter.
        let html = to_html_with_images("![pic](pic.png)", |url| {
            assert_eq!(url, "pic.png");
            Some("data:image/png;base64,AAAA".to_string())
        });
        assert!(
            html.contains("data:image/png;base64,AAAA"),
            "expected inlined data uri, got: {html}"
        );
    }

    #[test]
    fn leaves_image_url_when_resolver_returns_none() {
        let html = to_html_with_images("![pic](https://example.com/p.png)", |_| None);
        assert!(html.contains("https://example.com/p.png"), "got: {html}");
    }

    #[test]
    fn highlight_css_has_rules_for_both_schemes() {
        let css = highlight_css();
        assert!(!css.trim().is_empty(), "highlight css should not be empty");
        assert!(
            css.contains("prefers-color-scheme: dark"),
            "expected a dark-mode block"
        );
    }
}
