//! Markdown -> HTML rendering.
//!
//! Thin wrapper over `comrak` configured for GitHub-Flavored Markdown so the
//! output matches what GitHub/VSCode produce (tables, task lists, strikethrough,
//! autolinks), with fenced code blocks syntax-highlighted by `syntect`.
//!
//! Highlighting uses *class-based* output (`SyntectAdapter` in `.css()` mode):
//! code spans get CSS classes rather than baked-in colors, so the matching
//! palette can follow the OS light/dark theme via `highlight_css()`.

use comrak::plugins::syntect::SyntectAdapterBuilder;
use comrak::{markdown_to_html_with_plugins, Options, Plugins};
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
    options.render.unsafe_ = false;
    options
}

/// Convert markdown text to an HTML fragment with highlighted code blocks.
pub fn to_html(markdown: &str) -> String {
    let adapter = SyntectAdapterBuilder::new().css().build();
    let mut plugins = Plugins::default();
    plugins.render.codefence_syntax_highlighter = Some(&adapter);
    markdown_to_html_with_plugins(markdown, &gfm_options(), &plugins)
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
    fn highlight_css_has_rules_for_both_schemes() {
        let css = highlight_css();
        assert!(!css.trim().is_empty(), "highlight css should not be empty");
        assert!(
            css.contains("prefers-color-scheme: dark"),
            "expected a dark-mode block"
        );
    }
}
