# Syntax highlighting

mdview highlights fenced code blocks with `syntect`, themed to match light/dark.

## Rust

```rust
use std::collections::HashMap;

fn word_count(text: &str) -> HashMap<&str, usize> {
    let mut counts = HashMap::new();
    for word in text.split_whitespace() {
        *counts.entry(word).or_insert(0) += 1;
    }
    counts
}
```

## TypeScript

```typescript
type Buffer = { target: string; title: string; html: string };

function nextBuffer(buffers: Buffer[], active: number): number {
  return (active + 1) % buffers.length;
}
```

## Shell

```sh
mdview ./examples/demo.md       # local file
mdview myhost:notes/readme.md   # remote over SSH
mdview ~/projects/              # a folder, opens the tree
```

## JSON

```json
{
  "name": "mdview",
  "fast": true,
  "dependencies": ["tauri", "comrak", "syntect", "russh"]
}
```
