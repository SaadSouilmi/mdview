const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (sel) => document.querySelector(sel);
const preview = () => $("#preview");
const treeEl = () => $("#tree");
const statusEl = () => $("#status");

let currentTarget = null; // re-openable target of the shown document
let zoom = 1.0;

// ---------------------------------------------------------------------------
// Startup
// ---------------------------------------------------------------------------

async function loadHighlightCss() {
  try {
    $("#highlight-css").textContent = await invoke("highlight_css");
  } catch {
    /* highlighting is non-essential */
  }
}

async function listenForChanges() {
  await listen("file-changed", (e) => {
    const top = preview().scrollTop;
    applyDocument(e.payload);
    preview().scrollTo(0, top);
  });
}

async function start() {
  await loadHighlightCss();
  await listenForChanges();
  preview().addEventListener("scroll", updateStatus);

  let s;
  try {
    s = await invoke("startup");
  } catch (err) {
    showError(err);
    return;
  }
  if (s.error) {
    showError(s.error);
  } else if (s.document) {
    showDocument(s.document);
  }
  if (s.treeRoot) {
    await initTree(s.treeRoot);
    if (!s.document) {
      preview().innerHTML = `<p class="loading">Select a file from the tree (Tab) to preview it.</p>`;
    }
  }
  updateStatus();
}

function applyDocument(doc) {
  preview().innerHTML = doc.html;
  if (doc.title) document.title = doc.title;
  if (doc.path) currentTarget = doc.path;
  applyZoom();
}

function showDocument(doc) {
  applyDocument(doc);
  preview().scrollTo(0, 0);
  updateStatus();
}

function showError(msg) {
  preview().innerHTML = `<pre class="error">${msg}</pre>`;
  updateStatus();
}

async function openTarget(target, force = false) {
  try {
    showDocument(await invoke("open", { target, force }));
  } catch (err) {
    const msg = String(err);
    if (msg.startsWith("TOO_LARGE:")) {
      const mb = (parseInt(msg.slice("TOO_LARGE:".length), 10) / (1024 * 1024)).toFixed(1);
      if (confirm(`This file is ${mb} MB. Open it anyway?`)) {
        openTarget(target, true);
      }
      return;
    }
    showError(err);
  }
}

// ---------------------------------------------------------------------------
// Status line
// ---------------------------------------------------------------------------

function updateStatus() {
  const p = preview();
  const range = p.scrollHeight - p.clientHeight;
  const pct = range > 1 ? Math.round((p.scrollTop / range) * 100) : 100;
  const label = currentTarget || "mdview";
  statusEl().innerHTML = `<span>${label}</span><span>${pct}%</span>`;
}

// ---------------------------------------------------------------------------
// Scrolling & zoom (preview is the scroll container)
// ---------------------------------------------------------------------------

const STEP = 64;

function scrollBy(dy) {
  preview().scrollBy(0, dy);
}

function applyZoom() {
  preview().style.fontSize = `${(16 * zoom).toFixed(1)}px`;
}

function setZoom(z) {
  zoom = Math.min(3, Math.max(0.5, z));
  applyZoom();
}

// ---------------------------------------------------------------------------
// File tree (lazy, keyboard-navigable)
// ---------------------------------------------------------------------------

let roots = [];
let selected = 0;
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
  return { ...entry, depth, expanded: false, children: null };
}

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
// In-page search (/, n, N)
// ---------------------------------------------------------------------------

let matches = [];
let matchIdx = -1;

function clearHighlights() {
  preview()
    .querySelectorAll("mark.search-hit")
    .forEach((m) => m.replaceWith(document.createTextNode(m.textContent)));
  preview().normalize();
  matches = [];
  matchIdx = -1;
}

function highlight(term) {
  clearHighlights();
  if (!term) return;
  const lower = term.toLowerCase();
  const walker = document.createTreeWalker(preview(), NodeFilter.SHOW_TEXT, null);
  const textNodes = [];
  while (walker.nextNode()) {
    if (walker.currentNode.nodeValue.toLowerCase().includes(lower)) {
      textNodes.push(walker.currentNode);
    }
  }
  for (const node of textNodes) {
    const text = node.nodeValue;
    const frag = document.createDocumentFragment();
    let i = 0;
    let idx;
    const low = text.toLowerCase();
    while ((idx = low.indexOf(lower, i)) !== -1) {
      if (idx > i) frag.appendChild(document.createTextNode(text.slice(i, idx)));
      const mark = document.createElement("mark");
      mark.className = "search-hit";
      mark.textContent = text.slice(idx, idx + term.length);
      frag.appendChild(mark);
      matches.push(mark);
      i = idx + term.length;
    }
    if (i < text.length) frag.appendChild(document.createTextNode(text.slice(i)));
    node.replaceWith(frag);
  }
  $("#prompt-count").textContent = matches.length ? `${matches.length} matches` : "no matches";
  if (matches.length) focusMatch(0);
}

function focusMatch(i) {
  if (!matches.length) return;
  if (matchIdx >= 0 && matches[matchIdx]) matches[matchIdx].classList.remove("current");
  matchIdx = (i + matches.length) % matches.length;
  const m = matches[matchIdx];
  m.classList.add("current");
  m.scrollIntoView({ block: "center" });
  $("#prompt-count").textContent = `${matchIdx + 1}/${matches.length}`;
}

// ---------------------------------------------------------------------------
// Prompt bar (shared by search and open)
// ---------------------------------------------------------------------------

let promptMode = null; // "search" | "open" | null

function openPrompt(mode, label) {
  promptMode = mode;
  $("#prompt-label").textContent = label;
  $("#prompt-count").textContent = "";
  const input = $("#prompt-input");
  input.value = "";
  $("#prompt").classList.remove("hidden");
  input.focus();
}

function closePrompt() {
  promptMode = null;
  $("#prompt").classList.add("hidden");
  preview().focus();
}

$("#prompt-input").addEventListener("input", (e) => {
  if (promptMode === "search") highlight(e.target.value);
});

$("#prompt-input").addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    if (promptMode === "search") clearHighlights();
    closePrompt();
    e.preventDefault();
  } else if (e.key === "Enter") {
    const val = e.target.value;
    if (promptMode === "open") {
      closePrompt();
      if (val.trim()) openTarget(val.trim());
    } else {
      // keep highlights; leave search bar so n/N work
      closePrompt();
    }
    e.preventDefault();
  }
});

// ---------------------------------------------------------------------------
// Global keybindings (zathura-style)
// ---------------------------------------------------------------------------

function isTyping(el) {
  return el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.isContentEditable);
}

window.addEventListener("keydown", (e) => {
  if (isTyping(e.target) || e.metaKey || e.ctrlKey || e.altKey) return;

  // Tree navigation owns j/k/h/l/Enter while the sidebar is focused.
  if (treeActive && !treeEl().classList.contains("hidden")) {
    if (["j", "k", "h", "l", "Enter", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"].includes(e.key)) {
      handleTreeKey(e);
      return;
    }
  }

  switch (e.key) {
    case "q":
      invoke("quit");
      break;
    case "Tab":
      if (roots.length > 0) {
        showTree(treeEl().classList.contains("hidden"));
        if (treeActive) renderTree();
      }
      break;
    case "j":
    case "ArrowDown":
      scrollBy(STEP);
      break;
    case "k":
    case "ArrowUp":
      scrollBy(-STEP);
      break;
    case "d":
      scrollBy(preview().clientHeight / 2);
      break;
    case "u":
      scrollBy(-preview().clientHeight / 2);
      break;
    case "g":
      preview().scrollTo(0, 0);
      break;
    case "G":
      preview().scrollTo(0, preview().scrollHeight);
      break;
    case "/":
      openPrompt("search", "/");
      break;
    case "n":
      if (matches.length) focusMatch(matchIdx + 1);
      break;
    case "N":
      if (matches.length) focusMatch(matchIdx - 1);
      break;
    case "o":
      openPrompt("open", "open:");
      break;
    case "r":
      if (currentTarget) openTarget(currentTarget);
      break;
    case "+":
    case "=":
      setZoom(zoom + 0.1);
      break;
    case "-":
      setZoom(zoom - 0.1);
      break;
    case "0":
      setZoom(1.0);
      break;
    default:
      return;
  }
  e.preventDefault();
});

window.addEventListener("DOMContentLoaded", start);
