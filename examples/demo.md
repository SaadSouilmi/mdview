# mdview

A fast, keyboard-driven markdown previewer with **seamless SSH** support.
It pops a clean window, renders like VSCode, and opens files over SSH with
*nothing* installed on the remote.

> Edit in your own editor; mdview live-reloads the preview. No copying files,
> no compiling markdown, no heavy app.

## Why it exists

I wanted a snappy, barebones way to *view* markdown — local or on a remote box —
without launching something heavy. So I made one.

## Images render too

Local (and remote) images are read through the same file source and inlined, so
they show up even over SSH:

![a sample image](sample.png)

## Things it renders nicely

- **Bold**, *italic*, ~~strikethrough~~, and `inline code`
- [Links](https://example.com) and autolinks
- Nested lists
  - with sub-items
  - and more
- Task lists:
  - [x] Local file rendering
  - [x] SSH / SFTP remote files
  - [x] File tree + live reload
  - [ ] Your next idea

## Syntax-highlighted code

```rust
fn main() {
    let greeting = "hello from a code block";
    for word in greeting.split_whitespace() {
        println!("{word}");
    }
}
```

```python
def fib(n: int) -> int:
    a, b = 0, 1
    for _ in range(n):
        a, b = b, a + b
    return a
```

## Math (KaTeX)

Inline math like $e^{i\pi} + 1 = 0$ renders in the flow of text, and display
math gets its own centered line:

$$\int_{-\infty}^{\infty} e^{-x^2}\,dx = \sqrt{\pi}$$

## Tables

| Feature        | Status      | Notes                        |
|----------------|-------------|------------------------------|
| Local render   | ✅ working  | GitHub-flavored markdown     |
| Remote (SSH)   | ✅ working  | reuses your ~/.ssh/config    |
| Live reload    | ✅ working  | edit anywhere, preview updates |
| File tree      | ✅ working  | lazy, keyboard-navigable     |

## Keyboard-driven

Scroll with `j`/`k`, search with `/`, zoom with `+`/`-`, toggle the tree with
`Tab`, and quit with `q` — zathura-style.

---

*Built with Rust + Tauri. One small self-contained binary.*
