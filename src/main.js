const { invoke } = window.__TAURI__.core;

const preview = () => document.querySelector("#preview");

// Render whatever the backend resolves from the CLI target (or the welcome doc).
async function loadInitial() {
  try {
    const doc = await invoke("load_initial");
    showDocument(doc);
  } catch (err) {
    preview().innerHTML = `<pre class="error">${err}</pre>`;
  }
}

function showDocument(doc) {
  preview().innerHTML = doc.html;
  document.title = doc.title || "mdview";
  window.scrollTo(0, 0);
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

window.addEventListener("DOMContentLoaded", loadInitial);
