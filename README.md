# mdview

A fast, keyboard-driven markdown previewer with **seamless SSH** support.

Pops a clean window (zathura-style), renders markdown the way VSCode does, and
can open files and folders on a remote machine over SSH — with **nothing
installed on the remote**.

> A small utility I vibecoded on the side because I wanted a snappy, barebones
> way to view markdown — without launching a heavy program, copying files around,
> or compiling the markdown to HTML first. Just `mdview file.md` and a window pops
> up. It scratches my own itch; use it if it scratches yours.

![mdview](docs/screenshot.png)

## Features

- VSCode-like rendering (GitHub-Flavored Markdown via `comrak`) with
  syntax-highlighted code blocks (`syntect`), light/dark aware.
- Open local **or** remote files over SSH/SFTP — reuses your `~/.ssh/config`,
  keys, and ssh-agent, including `ProxyJump` for hosts behind a gateway. No
  sshfs, no remote agent, no macFUSE.
- Lazy file-tree sidebar for browsing directories (local or remote).
- Renders embedded images — local **and** remote ones are read through the same
  SSH/SFTP path and inlined, so they show up over SSH too.
- Renders math with KaTeX: inline `$…$` and display `$$…$$` (vendored locally,
  works offline).
- Views **PDFs** too (via PDF.js, loaded only when you open one) — including
  remote PDFs over SSH, without copying them down first.
- Opens plain text files as raw text — only `.md`/`.markdown` get the markdown
  treatment, so a `.txt`, log, or config file shows verbatim.
- Clicking a link: `#anchors` scroll, relative links open in a new tab, and
  http(s) links to documents (`.md`/`.pdf`/text — e.g. a raw GitHub URL) are
  fetched and opened in a tab; actual web pages open in your browser.
- Live reload: edit in your own editor, the preview updates itself.
- Keyboard-driven, zathura-style.

## Usage

```sh
mdview ./notes/readme.md        # local file
mdview ./docs/                  # local folder (opens the tree)
mdview myhost:notes/readme.md   # remote file over SSH
mdview myhost:project/          # remote folder (opens the tree)
mdview                          # empty window; press o to open
```

`myhost` is any alias from your `~/.ssh/config`. `HostName`, `User`, `Port`,
`IdentityFile`, and `ProxyJump` are honoured, so a host only reachable through a
gateway works the same as it does with `ssh` — the hops are dialled in turn and
the session is tunnelled through them.

## Keybindings

| Key | Action |
|-----|--------|
| `j` / `k`, `↓` / `↑` | scroll down / up |
| `d` / `u` | half-page down / up |
| `g` / `G` | top / bottom |
| `/`, `n` / `N` | search, next / previous match |
| `+` / `-` / `0` | zoom in / out / reset |
| `1`–`9` or `⌘`+`1`–`9` | jump to buffer/tab N |
| `[` / `]` | previous / next buffer |
| `x` | close current buffer |
| `Tab` | toggle file tree |
| `o` | open a file/folder by path |
| `s` | save/download the current file to a local path (scp for remote) |
| `r` | refresh current file |
| `R` | rescan the file tree for new/removed files (keeps open buffers) |
| `q` | quit |

Open several files and they become **buffers** — a tab strip appears across the
top; switch with the number keys or `[` / `]`.

In the tree: `j`/`k` move, `l`/`h` expand/collapse, `Enter` opens.

## Install

Build a self-contained release binary and put it on your `PATH`:

```sh
npm install
cargo build --release --manifest-path src-tauri/Cargo.toml
install -m 755 src-tauri/target/release/mdview ~/.local/bin/mdview
codesign --force --sign - ~/.local/bin/mdview   # macOS only
```

**macOS note:** re-run `codesign --force --sign -` after every rebuild/reinstall.
Replacing an ad-hoc-signed binary in place leaves a stale code-signing cache, and
the OS will `Killed: 9` it on launch until it's re-signed. Using `install` (which
creates a new file) plus the re-sign avoids this.

## Development

```sh
npm install
npm run tauri dev        # run in dev
cargo test --manifest-path src-tauri/Cargo.toml   # run tests
npm run tauri build      # build a release bundle
```

Built with Rust + Tauri (system webview). See
`docs/design-plans/2026-06-25-ssh-markdown-previewer.md` for the full design.

## Status

All eight implementation phases are complete, and opening remote files over
SSH is verified working end-to-end against a real host. Remaining polish:
transparent reconnect on a dropped connection is unit-tested but not yet
exercised against a real drop; push-based watching (notify/inotifywait) and a
"reconnecting…" indicator are deferred.

## License

[MIT](LICENSE) © Saad Souilmi
