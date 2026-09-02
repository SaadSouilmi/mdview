const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (sel) => document.querySelector(sel);
const preview = () => $("#preview");
const treeEl = () => $("#tree");
const statusEl = () => $("#status");
const bufBar = () => $("#buffers");

let zoom = 1.0;

// ---------------------------------------------------------------------------
// Buffers: multiple open files, switch with 1-9 / [ ] , close with x
// ---------------------------------------------------------------------------

// buffer: { target, title, html, scrollTop }
let buffers = [];
let active = -1;

function findBuffer(target) {
  return buffers.findIndex((b) => b.target === target);
}

// Add a freshly opened document as a buffer (or focus it if already open).
// PDFs render once into a DOM node (kept on the buffer so tab switches don't
// re-render); markdown keeps its HTML string.
async function addBuffer(doc) {
  const target = doc.path || doc.title;
  const existing = findBuffer(target);
  if (existing !== -1) {
    focusBuffer(existing);
    return;
  }
  const buf = {
    target,
    title: doc.title || "mdview",
    kind: doc.kind || "markdown",
    html: doc.html || "",
    node: null,
    scrollTop: 0,
  };
  if (buf.kind === "pdf") buf.node = await renderPdf(doc.pdfBase64);
  buffers.push(buf);
  active = buffers.length - 1;
  paintActive(true);
  renderBuffers();
  // The backend started watching this file as part of `open`/`startup`.
}

function focusBuffer(i) {
  if (i < 0 || i >= buffers.length || i === active) return;
  if (active >= 0) buffers[active].scrollTop = preview().scrollTop;
  active = i;
  paintActive(false);
  renderBuffers();
  // Re-point the live-reload watcher at the now-focused file.
  invoke("watch", { target: buffers[active].target });
}

function closeBuffer(i) {
  if (i < 0 || i >= buffers.length) return;
  buffers.splice(i, 1);
  if (buffers.length === 0) {
    active = -1;
    preview().innerHTML = `<p class="loading">No open buffers. Press o to open a file, or Tab for the tree.</p>`;
    renderBuffers();
    updateStatus();
    return;
  }
  active = Math.min(i, buffers.length - 1);
  paintActive(false);
  renderBuffers();
  invoke("watch", { target: buffers[active].target });
}

function nextBuffer() {
  if (buffers.length) focusBuffer((active + 1) % buffers.length);
}
function prevBuffer() {
  if (buffers.length) focusBuffer((active - 1 + buffers.length) % buffers.length);
}
function gotoBuffer(n) {
  if (n >= 1 && n <= buffers.length) focusBuffer(n - 1);
}

// --- PDF rendering (PDF.js, loaded lazily on first PDF open) ---------------

let pdfjsLib = null;

async function ensurePdfjs() {
  if (!pdfjsLib) {
    pdfjsLib = await import("./pdfjs/pdf.mjs");
    pdfjsLib.GlobalWorkerOptions.workerSrc = new URL(
      "./pdfjs/pdf.worker.mjs",
      import.meta.url
    ).href;
  }
  return pdfjsLib;
}

function base64ToUint8(b64) {
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return bytes;
}

// Render a base64 PDF into a scrollable container of page canvases.
async function renderPdf(base64) {
  const container = document.createElement("div");
  container.className = "pdf-view";
  try {
    const lib = await ensurePdfjs();
    const pdf = await lib.getDocument({ data: base64ToUint8(base64) }).promise;
    const dpr = window.devicePixelRatio || 1;
    for (let n = 1; n <= pdf.numPages; n++) {
      const page = await pdf.getPage(n);
      const viewport = page.getViewport({ scale: 1.5 });
      const canvas = document.createElement("canvas");
      canvas.className = "pdf-page";
      const ctx = canvas.getContext("2d");
      canvas.width = viewport.width * dpr;
      canvas.height = viewport.height * dpr;
      canvas.style.width = `${viewport.width}px`;
      canvas.style.height = `${viewport.height}px`;
      ctx.scale(dpr, dpr);
      container.appendChild(canvas);
      await page.render({ canvasContext: ctx, viewport }).promise;
    }
  } catch (e) {
    container.innerHTML = `<pre class="error">Failed to render PDF: ${e}</pre>`;
  }
  return container;
}

// Render the active buffer's HTML into the preview.
// Typeset any $…$ / $$…$$ that comrak marked with data-math-style, using KaTeX.
// Escaped literal text comes back raw via textContent. Errors render in place
// (throwOnError:false) so one bad formula doesn't blank the doc.
function renderMath() {
  if (typeof katex === "undefined") return;
  preview()
    .querySelectorAll("[data-math-style]")
    .forEach((el) => {
      if (el.dataset.mathDone) return;
      try {
        katex.render(el.textContent, el, {
          displayMode: el.getAttribute("data-math-style") === "display",
          throwOnError: false,
        });
        el.dataset.mathDone = "1";
      } catch {
        /* leave the raw text if KaTeX chokes */
      }
    });
}

function paintActive(scrollTop) {
  const b = buffers[active];
  if (b.kind === "pdf" && b.node) {
    preview().replaceChildren(b.node);
  } else {
    preview().innerHTML = b.html;
    renderMath();
  }
  document.title = b.title || "mdview";
  applyZoom();
  preview().scrollTo(0, scrollTop === true ? 0 : b.scrollTop || 0);
  updateStatus();
}

function shortName(target) {
  // Trailing path component, keep host: prefix if remote.
  const name = target.split("/").pop() || target;
  return name || target;
}

function renderBuffers() {
  const bar = bufBar();
  if (buffers.length === 0) {
    bar.classList.add("hidden");
    bar.innerHTML = "";
    return;
  }
  bar.classList.remove("hidden");
  bar.innerHTML = "";
  buffers.forEach((b, i) => {
    const tab = document.createElement("div");
    tab.className = "buffer-tab" + (i === active ? " active" : "");
    tab.title = b.target;

    const idx = document.createElement("span");
    idx.className = "idx";
    idx.textContent = i + 1;

    const label = document.createElement("span");
    label.textContent = shortName(b.target);

    const close = document.createElement("span");
    close.className = "close";
    close.textContent = "✕";
    close.addEventListener("click", (e) => {
      e.stopPropagation();
      closeBuffer(i);
    });

    tab.append(idx, label, close);
    tab.addEventListener("click", () => focusBuffer(i));
    bar.appendChild(tab);
  });
}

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
  await listen("file-changed", async (e) => {
    const doc = e.payload;
    if (active < 0) return;
    // The watcher only tracks the active buffer; update it in place.
    const b = buffers[active];
    const top = preview().scrollTop;
    if (doc.kind === "pdf") {
      b.kind = "pdf";
      b.node = await renderPdf(doc.pdfBase64);
      preview().replaceChildren(b.node);
    } else {
      b.kind = "markdown";
      b.html = doc.html;
      b.node = null;
      preview().innerHTML = doc.html;
      renderMath();
    }
    if (doc.title) document.title = doc.title;
    preview().scrollTo(0, top);
  });
}

// Intercept link clicks so the webview never navigates away from the app.
// External links open in the system browser, #anchors scroll within the
// preview, and relative links open as a new buffer.
function handleLinkClick(e) {
  const a = e.target.closest("a");
  if (!a) return;
  const href = a.getAttribute("href");
  if (!href) return;
  e.preventDefault();

  if (href.startsWith("#")) {
    const id = decodeURIComponent(href.slice(1));
    const target = preview().querySelector(
      `[id="${CSS.escape(id)}"], [name="${CSS.escape(id)}"]`
    );
    if (target) target.scrollIntoView({ behavior: "smooth", block: "start" });
    return;
  }
  if (/^https?:/i.test(href)) {
    openTarget(href); // fetch in-app; falls back to browser if not a document
    return;
  }
  if (/^[a-z][a-z0-9+.-]*:/i.test(href)) {
    invoke("open_external", { url: href }); // mailto:, tel:, … -> browser
    return;
  }
  const resolved = resolveRelative(active >= 0 ? buffers[active].target : null, href);
  if (resolved) openTarget(resolved);
}

// Resolve a relative link against the current document's location.
function resolveRelative(base, href) {
  if (!base) return null;
  href = href.split(/[?#]/)[0];
  if (!href) return null;
  let host = "";
  let path = base;
  const m = base.match(/^([^/:]+):(.*)$/); // host:path
  if (m) {
    host = `${m[1]}:`;
    path = m[2];
  }
  const baseDir = path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "";
  const combined = href.startsWith("/") ? href : (baseDir ? `${baseDir}/${href}` : href);
  const parts = [];
  for (const seg of combined.split("/")) {
    if (seg === "" || seg === ".") continue;
    if (seg === "..") parts.pop();
    else parts.push(seg);
  }
  return host + (combined.startsWith("/") ? "/" : "") + parts.join("/");
}

async function start() {
  await loadHighlightCss();
  await listenForChanges();
  preview().addEventListener("scroll", updateStatus);
  preview().addEventListener("click", handleLinkClick);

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
    await addBuffer(s.document);
  }
  if (s.treeRoot) {
    await initTree(s.treeRoot);
    if (!s.document) {
      preview().innerHTML = `<p class="loading">Select a file from the tree (Tab) to preview it.</p>`;
    }
  }
  updateStatus();
}

function showError(msg) {
  preview().innerHTML = `<pre class="error">${msg}</pre>`;
  updateStatus();
}

// Open a target into a buffer (focus it if already open).
async function openTarget(target, force = false) {
  const existing = findBuffer(target);
  if (existing !== -1) {
    focusBuffer(existing);
    return;
  }
  try {
    await addBuffer(await invoke("open", { target, force }));
  } catch (err) {
    const msg = String(err);
    if (msg.includes("NOT_A_DOCUMENT")) {
      invoke("open_external", { url: target }); // a web page, not a doc -> browser
      return;
    }
    if (msg.startsWith("TOO_LARGE:")) {
      const mb = (parseInt(msg.slice("TOO_LARGE:".length), 10) / (1024 * 1024)).toFixed(1);
      if (confirm(`This file is ${mb} MB. Open it anyway?`)) openTarget(target, true);
      return;
    }
    showError(err);
  }
}

// Re-read and re-render the active buffer (manual refresh, r).
async function refreshActive() {
  if (active < 0) return;
  const target = buffers[active].target;
  try {
    const doc = await invoke("open", { target, force: true });
    const b = buffers[active];
    b.kind = doc.kind;
    if (doc.kind === "pdf") {
      b.html = "";
      b.node = await renderPdf(doc.pdfBase64);
    } else {
      b.html = doc.html;
      b.node = null;
    }
    paintActive(false);
  } catch (err) {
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
  const label = active >= 0 ? buffers[active].target : "mdview";
  const pos = buffers.length > 1 ? `${active + 1}/${buffers.length}  ·  ` : "";
  statusEl().innerHTML = `<span>${label}</span><span>${pos}${pct}%</span>`;
}

// ---------------------------------------------------------------------------
// Scrolling & zoom
// ---------------------------------------------------------------------------

const STEP = 64;
const scrollByPx = (dy) => preview().scrollBy(0, dy);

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
let treeRoot = null;

async function initTree(rootTarget) {
  treeRoot = rootTarget;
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

// Re-scan the tree from disk (picks up new/removed files) while preserving
// which folders are expanded and the current selection. Open buffers are
// untouched.
async function refreshTree() {
  if (!treeRoot) return;
  const expanded = new Set();
  const collect = (nodes) =>
    nodes.forEach((n) => {
      if (n.isDir && n.expanded) {
        expanded.add(n.target);
        if (n.children) collect(n.children);
      }
    });
  collect(roots);
  const selectedTarget = visibleNodes()[selected]?.target;

  roots = await buildLevel(treeRoot, 0, expanded);

  const vis = visibleNodes();
  const idx = vis.findIndex((n) => n.target === selectedTarget);
  selected = idx >= 0 ? idx : 0;
  renderTree();
}

// Rebuild one directory level, recursing into folders that were expanded.
async function buildLevel(target, depth, expanded) {
  let entries;
  try {
    entries = await invoke("list_dir", { target });
  } catch {
    return [];
  }
  const nodes = entries.map((e) => toNode(e, depth));
  for (const n of nodes) {
    if (n.isDir && expanded.has(n.target)) {
      n.children = await buildLevel(n.target, depth + 1, expanded);
      n.expanded = true;
    }
  }
  return nodes;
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
    const previewable = n.isMarkdown || n.name.toLowerCase().endsWith(".pdf");
    if (!n.isDir && !previewable) row.classList.add("dimmed");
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

let promptMode = null;

function openPrompt(mode, label, prefill = "") {
  promptMode = mode;
  $("#prompt-label").textContent = label;
  $("#prompt-count").textContent = "";
  const input = $("#prompt-input");
  input.value = prefill;
  $("#prompt").classList.remove("hidden");
  input.focus();
  input.select();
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
    const val = e.target.value.trim();
    const mode = promptMode;
    closePrompt();
    if (mode === "open" && val) openTarget(val);
    else if (mode === "save" && val) saveActiveTo(val);
    e.preventDefault();
  }
});

// Save/download the active buffer's file to a local path.
async function saveActiveTo(dest) {
  if (active < 0) return;
  try {
    const saved = await invoke("download", { target: buffers[active].target, dest });
    flashStatus(`✓ saved to ${saved}`);
  } catch (err) {
    flashStatus(`✗ ${err}`);
  }
}

// Filename portion of a target ("host:notes/f.md" -> "f.md").
function baseName(target) {
  let name = target.split("/").pop() || target;
  if (name.includes(":")) name = name.split(":").pop();
  return name || "download";
}

function promptSave() {
  if (active < 0) return;
  openPrompt("save", "save to:", `~/Downloads/${baseName(buffers[active].target)}`);
}

let flashTimer = null;
function flashStatus(msg) {
  statusEl().innerHTML = `<span>${msg}</span>`;
  if (flashTimer) clearTimeout(flashTimer);
  flashTimer = setTimeout(updateStatus, 4000);
}

// ---------------------------------------------------------------------------
// Global keybindings (zathura-style)
// ---------------------------------------------------------------------------

function isTyping(el) {
  return el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.isContentEditable);
}

window.addEventListener("keydown", (e) => {
  // Cmd/Ctrl + 1-9 -> jump to tab N (browser-style), even from an input.
  if ((e.metaKey || e.ctrlKey) && !e.altKey && e.key >= "1" && e.key <= "9") {
    gotoBuffer(parseInt(e.key, 10));
    e.preventDefault();
    return;
  }

  if (isTyping(e.target) || e.metaKey || e.ctrlKey || e.altKey) return;

  // Tree navigation owns j/k/h/l/Enter while the sidebar is focused.
  if (treeActive && !treeEl().classList.contains("hidden")) {
    if (["j", "k", "h", "l", "Enter", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"].includes(e.key)) {
      handleTreeKey(e);
      return;
    }
  }

  // Buffer jump: digits 1-9.
  if (e.key >= "1" && e.key <= "9") {
    gotoBuffer(parseInt(e.key, 10));
    e.preventDefault();
    return;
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
    case "]":
      nextBuffer();
      break;
    case "[":
      prevBuffer();
      break;
    case "x":
      if (active >= 0) closeBuffer(active);
      break;
    case "j":
    case "ArrowDown":
      scrollByPx(STEP);
      break;
    case "k":
    case "ArrowUp":
      scrollByPx(-STEP);
      break;
    case "d":
      scrollByPx(preview().clientHeight / 2);
      break;
    case "u":
      scrollByPx(-preview().clientHeight / 2);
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
    case "s":
      promptSave();
      break;
    case "r":
      refreshActive();
      break;
    case "R":
      refreshTree();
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
