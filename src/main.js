const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const preview = () => document.querySelector("#preview");
const treeEl = () => document.querySelector("#tree");

// ---------------------------------------------------------------------------
// Startup
// ---------------------------------------------------------------------------

async function loadHighlightCss() {
  try {
    document.querySelector("#highlight-css").textContent = await invoke("highlight_css");
  } catch {
    /* highlighting is non-essential */
  }
}

// Live reload: backend pushes freshly rendered HTML; keep scroll position.
async function listenForChanges() {
  await listen("file-changed", (e) => {
    const doc = e.payload;
    const top = preview().scrollTop;
    preview().innerHTML = doc.html;
    if (doc.title) document.title = doc.title;
    preview().scrollTo(0, top);
  });
}

async function start() {
  await loadHighlightCss();
  await listenForChanges();
  let s;
  try {
    s = await invoke("startup");
  } catch (err) {
    preview().innerHTML = `<pre class="error">${err}</pre>`;
    return;
  }
  if (s.error) {
    preview().innerHTML = `<pre class="error">${s.error}</pre>`;
  } else if (s.document) {
    showDocument(s.document);
  }
  if (s.treeRoot) {
    await initTree(s.treeRoot);
    if (!s.document) {
      preview().innerHTML = `<p class="loading">Select a file from the tree (Tab) to preview it.</p>`;
    }
  }
}

function showDocument(doc) {
  preview().innerHTML = doc.html;
  document.title = doc.title || "mdview";
  preview().scrollTo(0, 0);
}

async function openTarget(target) {
  try {
    showDocument(await invoke("open", { target }));
  } catch (err) {
    preview().innerHTML = `<pre class="error">${err}</pre>`;
  }
}

// ---------------------------------------------------------------------------
// File tree (lazy, keyboard-navigable)
// ---------------------------------------------------------------------------

// node: { name, target, isDir, isMarkdown, depth, expanded, children|null }
let roots = [];
let selected = 0; // index into the flattened visible list
let treeActive = false;

async function initTree(rootTarget) {
  try {
    roots = (await invoke("list_dir", { target: rootTarget })).map((e) => toNode(e, 0));
  } catch (err) {
    treeEl().innerHTML = `<div class="tree-error">${err}</div>`;
    return;
  }
  selected = 0;
  renderTree();
  showTree(true);
}

function toNode(entry, depth) {
  return {
    name: entry.name,
    target: entry.target,
    isDir: entry.isDir,
    isMarkdown: entry.isMarkdown,
    depth,
    expanded: false,
    children: null,
  };
}

// Flatten currently-visible nodes (respecting expansion) in display order.
function visibleNodes() {
  const out = [];
  const walk = (nodes) => {
    for (const n of nodes) {
      out.push(n);
      if (n.isDir && n.expanded && n.children) walk(n.children);
    }
  };
  walk(roots);
  return out;
}

function renderTree() {
  const nodes = visibleNodes();
  if (selected >= nodes.length) selected = nodes.length - 1;
  if (selected < 0) selected = 0;
  treeEl().innerHTML = "";
  nodes.forEach((n, i) => {
    const row = document.createElement("div");
    row.className = "tree-row" + (i === selected ? " selected" : "");
    row.style.paddingLeft = `${0.5 + n.depth * 0.9}rem`;
    const icon = n.isDir ? (n.expanded ? "▾ " : "▸ ") : "  ";
    row.textContent = icon + n.name;
    if (!n.isDir && !n.isMarkdown) row.classList.add("dimmed");
    row.addEventListener("click", async () => {
      selected = i;
      await activate(n);
      renderTree();
    });
    treeEl().appendChild(row);
  });
  const sel = treeEl().querySelector(".selected");
  if (sel) sel.scrollIntoView({ block: "nearest" });
}

async function expand(node) {
  if (node.children === null) {
    try {
      node.children = (await invoke("list_dir", { target: node.target })).map((e) =>
        toNode(e, node.depth + 1)
      );
    } catch {
      node.children = [];
    }
  }
  node.expanded = true;
}

// Click / Enter behavior: dirs toggle, files open.
async function activate(node) {
  if (node.isDir) {
    if (node.expanded) node.expanded = false;
    else await expand(node);
  } else {
    openTarget(node.target);
  }
}

function showTree(show) {
  treeEl().classList.toggle("hidden", !show);
  treeActive = show;
}

async function handleTreeKey(e) {
  const nodes = visibleNodes();
  if (nodes.length === 0) return;
  const node = nodes[selected];
  switch (e.key) {
    case "j":
    case "ArrowDown":
      selected = Math.min(selected + 1, nodes.length - 1);
      renderTree();
      break;
    case "k":
    case "ArrowUp":
      selected = Math.max(selected - 1, 0);
      renderTree();
      break;
    case "l":
    case "ArrowRight":
      if (node.isDir && !node.expanded) {
        await expand(node);
        renderTree();
      }
      break;
    case "h":
    case "ArrowLeft":
      if (node.isDir && node.expanded) {
        node.expanded = false;
        renderTree();
      } else {
        selectParent(node, nodes);
      }
      break;
    case "Enter":
      await activate(node);
      renderTree();
      break;
    default:
      return;
  }
  e.preventDefault();
}

function selectParent(node, nodes) {
  for (let i = selected - 1; i >= 0; i--) {
    if (nodes[i].depth < node.depth) {
      selected = i;
      renderTree();
      return;
    }
  }
}

// ---------------------------------------------------------------------------
// Global keybindings (zathura-style). More land in Phase 7.
// ---------------------------------------------------------------------------

function isTyping(el) {
  return el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.isContentEditable);
}

window.addEventListener("keydown", (e) => {
  if (isTyping(e.target) || e.metaKey || e.ctrlKey || e.altKey) return;

  if (e.key === "q") {
    e.preventDefault();
    invoke("quit");
    return;
  }

  if (e.key === "Tab" && roots.length > 0) {
    e.preventDefault();
    showTree(treeEl().classList.contains("hidden"));
    if (treeActive) renderTree();
    return;
  }

  if (treeActive && !treeEl().classList.contains("hidden")) {
    handleTreeKey(e);
  }
});

window.addEventListener("DOMContentLoaded", start);
