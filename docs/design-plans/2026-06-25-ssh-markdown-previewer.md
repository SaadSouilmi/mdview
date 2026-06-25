# SSH Markdown Previewer (mdview) Design

## Summary

`mdview` is built as a single **Tauri** desktop application that pairs a native **Rust** backend (the "core") with a minimal system-webview frontend (the "shell"), communicating over Tauri's command/event bridge. The architecture deliberately follows a "functional core, imperative shell" split: all slow or stateful work — SSH networking, markdown parsing, and file watching — lives in Rust, while the webview does nothing but paint HTML and forward keystrokes. The keystone abstraction is a `Source` trait with two implementations, `LocalSource` (disk via `std::fs`) and `RemoteSource` (over SFTP), so that local and remote files flow through one identical set of code paths and the rest of the app never needs to know whether SSH is involved.

Remote access is achieved with zero remote installation by speaking SSH/SFTP directly from the client using the `russh` and `russh-sftp` crates, reusing the user's existing `~/.ssh/config`, keys, and ssh-agent. Markdown is converted to HTML by `comrak` (GitHub-Flavored Markdown) with code blocks syntax-highlighted by `syntect`, and a VSCode-like stylesheet gives the output its look. Live reload is handled by a `watch/` module that emits a single `file-changed` event from any of three interchangeable backends (SFTP mtime polling, local `notify`, or optional `inotifywait`), keeping the watching strategy swappable without UI changes. The work is sequenced across eight phases, from a hello-world Tauri scaffold through local rendering, styling, the SSH source, the file tree, live reload, keyboard UX, and finally error handling and resilience.

## Definition of Done

`mdview` is a fast, barebones, keyboard-driven markdown previewer that opens a desktop window (zathura-style) and renders markdown with a VSCode-like look. It works seamlessly against files on remote machines over SSH with zero remote installation.

The project is done when:

1. Running `mdview <file.md>` opens a window rendering that local markdown file with VSCode-like styling.
2. Running `mdview <host>:<path>` renders a markdown file located on a remote SSH host, using the user's existing `~/.ssh/config`, keys, and ssh-agent — with nothing installed on the remote.
3. Running `mdview <host>:<dir>/` opens a collapsible file-tree sidebar browsing the remote directory; selecting a `.md` file renders it.
4. The preview auto-refreshes when the open file changes on disk (local or remote), preserving scroll position.
5. The UI is fully keyboard-navigable (scroll, search, zoom, toggle tree, open, quit) in the style of zathura.
6. Local and remote files flow through identical code paths behind a single source abstraction.
7. Connection drops are handled gracefully (transparent reconnect); unrecoverable errors surface as clean messages, never crashes.

## Acceptance Criteria

### ssh-markdown-previewer.AC1: Local markdown renders
- **ssh-markdown-previewer.AC1.1 Success:** `mdview ./readme.md` opens a window showing the rendered HTML.
- **ssh-markdown-previewer.AC1.2 Success:** GFM features (tables, task lists, strikethrough, fenced code) render correctly.
- **ssh-markdown-previewer.AC1.3 Success:** Fenced code blocks are syntax-highlighted for known languages.
- **ssh-markdown-previewer.AC1.4 Failure:** A non-existent local path shows a clean "file not found" message, not a crash.
- **ssh-markdown-previewer.AC1.5 Edge:** An empty `.md` file renders an empty (not broken) preview.

### ssh-markdown-previewer.AC2: Remote markdown renders over SSH
- **ssh-markdown-previewer.AC2.1 Success:** `mdview host:notes/readme.md` renders the remote file using `~/.ssh/config`.
- **ssh-markdown-previewer.AC2.2 Success:** Auth uses ssh-agent, falling back to key files; no password is stored or prompted by the app.
- **ssh-markdown-previewer.AC2.3 Success:** A host alias with custom port / ProxyJump in `~/.ssh/config` resolves correctly.
- **ssh-markdown-previewer.AC2.4 Failure:** Unreachable host shows "can't reach `host`" while retaining the last render.
- **ssh-markdown-previewer.AC2.5 Failure:** Auth failure shows an explicit "authentication failed" message.
- **ssh-markdown-previewer.AC2.6 Failure:** Permission-denied on a file surfaces as a clean message.

### ssh-markdown-previewer.AC3: File-tree browsing
- **ssh-markdown-previewer.AC3.1 Success:** `mdview host:dir/` opens a sidebar listing that directory.
- **ssh-markdown-previewer.AC3.2 Success:** Expanding a folder lazily fetches only that folder's entries.
- **ssh-markdown-previewer.AC3.3 Success:** Selecting a `.md` file (Enter or click) renders it in the preview.
- **ssh-markdown-previewer.AC3.4 Success:** The tree is navigable by keyboard (`j/k/h/l`).

### ssh-markdown-previewer.AC4: Live reload
- **ssh-markdown-previewer.AC4.1 Success:** Editing the open local file re-renders the preview automatically.
- **ssh-markdown-previewer.AC4.2 Success:** Editing the open remote file re-renders within the poll interval.
- **ssh-markdown-previewer.AC4.3 Success:** Scroll position is preserved across an auto re-render.
- **ssh-markdown-previewer.AC4.4 Edge:** A burst of writes (truncate-then-write) produces one re-render, no flicker.
- **ssh-markdown-previewer.AC4.5 Edge:** Deleting the open file freezes on last render with a "file no longer exists" notice.

### ssh-markdown-previewer.AC5: Keyboard UX and launch modes
- **ssh-markdown-previewer.AC5.1 Success:** Scroll (`j/k`, `d/u`, `g/G`), search (`/`, `n/N`), zoom (`+/-/0`), `Tab`, `o`, `r`, `q` all work.
- **ssh-markdown-previewer.AC5.2 Success:** All four launch modes (local file, `host:file`, `host:dir/`, bare) resolve correctly.
- **ssh-markdown-previewer.AC5.3 Success:** Status line shows file path, host, connection state, and scroll %.

### ssh-markdown-previewer.AC6: Resilience
- **ssh-markdown-previewer.AC6.1 Success:** A dropped SSH connection reconnects transparently and resumes.
- **ssh-markdown-previewer.AC6.2 Edge:** A file above the size cap prompts for confirmation before loading.
- **ssh-markdown-previewer.AC6.3 Edge:** A binary/non-UTF-8 file shows "not a text file" instead of garbage.

## Glossary

- **Tauri**: A framework for building desktop apps with a Rust backend and a web-technology frontend rendered in the OS's native webview (lighter than Electron, which bundles Chromium). Provides a "command/event bridge" for the two sides to talk.
- **System webview**: The operating system's built-in browser engine (WebKit/WebView2) that Tauri uses to render the frontend, rather than shipping its own browser.
- **Tauri command / event bridge**: Tauri's IPC mechanism — the frontend invokes backend Rust functions ("commands") and the backend pushes asynchronous "events" to the frontend.
- **`russh` / `russh-sftp`**: Pure-Rust crates implementing the SSH protocol and SFTP subsystem, respectively, used to connect and transfer files without depending on a system `ssh` binary.
- **SFTP**: SSH File Transfer Protocol — a file-access protocol tunneled over an SSH connection, used here to list directories, read files, and stat metadata on the remote host.
- **`comrak`**: A Rust markdown-to-HTML rendering library that supports GitHub-Flavored Markdown.
- **GFM (GitHub-Flavored Markdown)**: A markdown dialect adding tables, task lists, strikethrough, and fenced code blocks on top of standard markdown.
- **`syntect`**: A Rust syntax-highlighting library (uses Sublime Text grammars/themes) that produces colorized HTML for fenced code blocks.
- **`notify`**: A Rust crate providing cross-platform filesystem change notifications, used as the local live-reload backend.
- **`inotifywait`**: A Linux command-line tool (from inotify-tools) that blocks until a watched file changes; used optionally over an SSH exec channel as a more responsive remote watch than polling.
- **mtime polling**: Repeatedly checking a file's modification timestamp on an interval to detect changes — the default remote watch strategy.
- **ssh-agent**: A background program that holds decrypted SSH private keys in memory so tools can authenticate without re-prompting for a passphrase.
- **`~/.ssh/config`**: The standard OpenSSH client configuration file defining host aliases, usernames, ports, identity files, and proxy settings.
- **ProxyJump**: An SSH config directive that routes a connection through one or more intermediate "jump" hosts to reach the target.
- **zathura**: A minimalist, keyboard-driven document viewer whose Vim-like UX (e.g. `j/k` scroll, `/` search) is the model for mdview's interface.
- **Debounce**: Collapsing a rapid burst of events into a single action after a short quiet period (~100ms here), so truncate-then-write saves trigger only one re-render.
- **Functional core, imperative shell**: An architecture pattern keeping pure, testable logic (parsing, rendering) separate from side-effecting I/O (network, disk), which is pushed to the edges.
- **Greenfield**: A project started from scratch with no pre-existing codebase or legacy constraints to follow.
- **Snapshot test**: A test that compares output (here, rendered HTML) against a stored reference to catch unintended changes.
- **Fake source**: An in-memory test double implementing the `Source` trait, enabling deterministic tests without real disk or network access.
- **KaTeX**: A JavaScript library that renders LaTeX math notation (`$math$`) in the browser; listed as an optional future add-on.
- **Mermaid**: A JavaScript library that renders diagrams from text descriptions in markdown; listed as an optional future add-on.
- **Shiki**: A syntax highlighter that uses the same engine as VSCode, mentioned as a possible swap for `syntect` to get a pixel-identical match.
- **sshfs / macFUSE**: A FUSE-based approach to mounting a remote filesystem locally over SSH; macFUSE requires a macOS kernel extension, which the design intentionally avoids by using in-app SFTP.

## Architecture

`mdview` is a single Tauri application: a native Rust backend ("core") plus a thin system-webview frontend ("shell"), communicating over Tauri's command/event bridge. All stateful and slow work (network, parsing, watching) lives in Rust; the webview only paints.

**Backend modules (`src-tauri/src/`):**

- `source/` — a `Source` trait abstracting file access, with two implementations: `LocalSource` (disk via `std::fs`) and `RemoteSource` (SFTP). Exposes `list_dir`, `read_file`, `stat`. The rest of the app is agnostic to local vs. remote.
- `ssh/` — owns the SSH session lifecycle via `russh` + `russh-sftp`: resolves `~/.ssh/config`, authenticates through ssh-agent then key files, holds one long-lived session per host, and transparently reconnects on a dead session.
- `render/` — converts markdown text to HTML using `comrak` (GitHub-Flavored Markdown), with code blocks syntax-highlighted by `syntect` during render.
- `watch/` — emits a single `file-changed` event from three interchangeable backends: mtime polling over SFTP (default remote), the `notify` crate (local), and optional `inotifywait` over an SSH exec channel (remote upgrade).
- `location.rs` — parses targets into `Local(path)` or `Remote { host, path }` and Tauri commands (`open`, `list_dir`, `toggle_tree`, `refresh`) bridging to the frontend.

**Frontend (`src/`):** one HTML page with a preview pane and a collapsible tree sidebar, a VSCode-like `markdown.css`, and a syntax-highlight theme. It listens for backend events (new HTML, `file-changed`) and swaps the DOM; it sends user actions back as Tauri commands. It contains no business logic and no knowledge that SSH exists.

**Data flow (open a remote file):** `mdview host:notes/readme.md` → `location.rs` parses `Remote` → `ssh/` ensures a session → `RemoteSource.read_file` fetches bytes over SFTP → `render/` produces highlighted HTML → frontend injects it into the preview pane → `watch/` begins polling `stat` and re-renders on change.

## Existing Patterns

This is a greenfield project — codebase investigation found no existing code to follow. The design introduces these patterns deliberately:

- **Functional core, imperative shell:** parsing/rendering (`render/`, `location.rs`) are pure and unit-testable; I/O (`ssh/`, `source/`, `watch/`) is isolated at the edges.
- **Source abstraction via trait:** `Source` makes local and remote access interchangeable, enabling an in-memory fake for tests and keeping remote/local logic unified.
- **Single event, multiple producers:** the `file-changed` event decouples the watcher backend from the frontend, so polling/inotify/local-notify are swappable without UI changes.

These align with Tauri's conventional split (`src-tauri/` Rust backend, `src/` webview frontend).

## Implementation Phases

<!-- START_PHASE_1 -->
### Phase 1: Project scaffolding
**Goal:** A Tauri app that opens a window and renders a hardcoded markdown string through the webview.

**Components:**
- `src-tauri/` Tauri + Rust project (Cargo manifest, `tauri.conf.json`, entry point)
- `src/` minimal frontend (one HTML page + bootstrap JS) with a preview pane element
- A temporary hardcoded-HTML path to prove the bridge works

**Dependencies:** None (first phase)

**Done when:** `cargo tauri dev` launches a window displaying rendered HTML. Operational verification only.
<!-- END_PHASE_1 -->

<!-- START_PHASE_2 -->
### Phase 2: Source abstraction and local rendering
**Goal:** Open a real local markdown file and render it as HTML.

**Components:**
- `Source` trait + `LocalSource` in `src-tauri/src/source/`
- `render/` module wrapping `comrak` (markdown text → HTML)
- `location.rs` target parsing (`Local`/`Remote`) and an `open` Tauri command
- Frontend injects returned HTML into the preview pane

**Dependencies:** Phase 1

**Done when:** `mdview ./file.md` renders the file; tests cover markdown→HTML output (snapshot) and `Local`/`Remote` parsing. Covers DoD #1, #6.
<!-- END_PHASE_2 -->

<!-- START_PHASE_3 -->
### Phase 3: VSCode-like styling and syntax highlighting
**Goal:** Make rendered output look like VSCode, with highlighted code blocks.

**Components:**
- `markdown.css` modeled on VSCode's rendered-markdown styles (fonts, headings, tables, blockquotes, code blocks)
- `syntect` integration in `render/` to emit pre-highlighted code HTML
- A syntax-highlight theme bundled with the app

**Dependencies:** Phase 2

**Done when:** Headings, tables, task lists, and fenced code blocks render with VSCode-like styling and correct language highlighting; tests verify highlighted output is produced for known languages. Covers DoD #1.
<!-- END_PHASE_3 -->

<!-- START_PHASE_4 -->
### Phase 4: SSH/SFTP remote source
**Goal:** Render a markdown file located on a remote SSH host with zero remote install.

**Components:**
- `ssh/` module: session lifecycle, `~/.ssh/config` resolution (hostname, user, port, IdentityFile, ProxyJump), ssh-agent-then-keyfile auth, long-lived reused session — via `russh` + `russh-sftp`
- `RemoteSource` implementing `Source` over SFTP (`list_dir`, `read_file`, `stat`)

**Dependencies:** Phase 2 (Source trait)

**Done when:** `mdview host:path.md` renders a remote file using existing SSH config/keys; integration test exercises the SFTP read path against a local SSH server. Covers DoD #2, #6.
<!-- END_PHASE_4 -->

<!-- START_PHASE_5 -->
### Phase 5: File-tree sidebar
**Goal:** Browse a directory (local or remote) and open files from a sidebar.

**Components:**
- Frontend collapsible tree component (lazy expansion, keyboard nav `j/k/h/l`, `Enter` to open)
- `list_dir` Tauri command backed by `Source.list_dir` (fetches only expanded nodes)
- Markdown vs. non-markdown visual distinction/filter

**Dependencies:** Phase 2 (Source), Phase 4 (RemoteSource for remote trees)

**Done when:** `mdview host:dir/` opens the tree; expanding lazily lists directories; selecting a `.md` file renders it; tests cover lazy listing via the fake source. Covers DoD #3.
<!-- END_PHASE_5 -->

<!-- START_PHASE_6 -->
### Phase 6: Live reload
**Goal:** Auto-refresh the preview when the open file changes, preserving scroll.

**Components:**
- `watch/` module emitting one `file-changed` event from: mtime polling over SFTP (default remote), `notify` (local), optional `inotifywait` over SSH exec (remote upgrade, silent fallback to polling)
- Debounce (~100ms) coalescing burst writes; skip empty/identical renders
- Frontend re-renders on event while preserving scroll position

**Dependencies:** Phase 2 (local), Phase 4 (remote)

**Done when:** Editing a local and a remote file triggers re-render without scroll jump; tests verify mtime-change → event logic deterministically via the fake source. Covers DoD #4.
<!-- END_PHASE_6 -->

<!-- START_PHASE_7 -->
### Phase 7: Keyboard UX and launch modes
**Goal:** Full zathura-style keyboard control and CLI entry points.

**Components:**
- Keybindings: scroll (`j/k`, arrows, `d/u`, `g/G`), incremental search (`/`, `n/N`), zoom (`+/-/0`), toggle tree (`Tab`), open prompt (`o`), refresh (`r`), quit (`q`)
- Bottom status line (file path, host, connection state, scroll %)
- CLI argument parsing for the four launch modes (local file, remote file, remote dir, bare)

**Dependencies:** Phases 2–6

**Done when:** All listed keys work; the four launch modes resolve correctly; tests cover CLI argument → `Location` parsing. Covers DoD #5.
<!-- END_PHASE_7 -->

<!-- START_PHASE_8 -->
### Phase 8: Error handling and resilience
**Goal:** Graceful failure and recovery across all error modes.

**Components:**
- Transparent reconnect on dead SSH session with retry; status line "reconnecting…"
- Clean UI messages for host-unreachable, auth-failure, permission-denied, file-deleted
- Large-file size cap (confirm above threshold); binary/non-UTF-8 detection
- Last-good-render retained on transient failure (no blanking)

**Dependencies:** Phases 4, 6

**Done when:** Simulated connection drop recovers without crash; each error mode surfaces a defined message; oversized and binary files are handled; tests cover reconnect logic and error mapping. Covers DoD #7.
<!-- END_PHASE_8 -->

## Additional Considerations

**Optional rendering extras (out of scope, off by default):** KaTeX (`$math$`) and Mermaid diagrams are drop-in webview libraries that can be added later without architectural change. Shiki could replace `syntect` for a pixel-identical VSCode match if desired.

**Security:** the app never stores or prompts for passwords; all authentication delegates to ssh-agent and key files, matching the `ssh` command's behavior.

**Cross-platform note:** the in-app SFTP path deliberately avoids sshfs/macFUSE, so there is no kernel-extension dependency on macOS.
