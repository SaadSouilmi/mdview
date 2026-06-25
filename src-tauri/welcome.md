# mdview

A fast, keyboard-driven markdown previewer with **seamless SSH** support.

You launched mdview with no file. Open one with:

```sh
mdview ./notes/readme.md      # a local file
mdview myhost:notes/readme.md # a file over SSH (Phase 4)
```

### What works today

- [x] Local file rendering (`mdview ./file.md`)
- [x] GitHub-Flavored Markdown: tables, ~~strikethrough~~, task lists
- [x] `q` to quit
- [ ] Syntax highlighting (Phase 3)
- [ ] SSH file access (Phase 4)
- [ ] File tree (Phase 5)
- [ ] Live reload (Phase 6)

| Feature      | Status   |
|--------------|----------|
| Local render | working  |
| Remote (SSH) | planned  |

> Built with Rust + Tauri. No bundled browser, no sshfs.
