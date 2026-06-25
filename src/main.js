const { invoke } = window.__TAURI__.core;

// Phase 1: a hardcoded document proving the full render pipeline
// (JS sends markdown -> Rust renders with comrak -> JS injects HTML).
// Phase 2 replaces this with file contents read through a `Source`.
const SAMPLE = `# mdview

A fast, keyboard-driven markdown previewer with **seamless SSH** support.

## Phase 1 is alive

If you can read this *rendered*, the pipeline works:
text leaves the webview, \`comrak\` turns it into HTML in Rust, and it comes back.

### Things GFM gives us for free

- [x] Headings, **bold**, *italic*, ~~strikethrough~~
- [x] Task lists (like this one)
- [ ] Syntax highlighting (Phase 3)
- [ ] SSH file access (Phase 4)

| Feature      | Status   |
|--------------|----------|
| Local render | working  |
| Remote (SSH) | planned  |

> Built with Rust + Tauri. No bundled browser, no sshfs.

\`\`\`rust
fn main() {
    println!("hello from a code block");
}
\`\`\`
`;

async function renderPreview(markdown) {
  const preview = document.querySelector("#preview");
  try {
    preview.innerHTML = await invoke("render_markdown", { text: markdown });
  } catch (err) {
    preview.innerHTML = `<pre class="error">Render failed: ${err}</pre>`;
  }
}

// Keyboard bindings (zathura-style). More land in Phase 7.
function isTyping(el) {
  return el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.isContentEditable);
}

window.addEventListener("keydown", (e) => {
  if (isTyping(e.target) || e.metaKey || e.ctrlKey || e.altKey) return;
  if (e.key === "q") {
    e.preventDefault();
    invoke("quit");
  }
});

window.addEventListener("DOMContentLoaded", () => {
  renderPreview(SAMPLE);
});
