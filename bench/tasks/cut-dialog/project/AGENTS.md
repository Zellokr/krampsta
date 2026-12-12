# Darkroom

A desktop app to pick photos and export them, drawn with Rune (`rune`, `rune-kit`).

- `src/state.rs` is what the app knows and does; `src/view.rs`, the window; `src/export.rs`, the
  export dialog; `src/keys.rs`, the keys of the elements, which tests and scripts look for: keep them.
- Rune's API changes often. Don't guess a method: read it in Cargo's checkout of the revision that
  `Cargo.toml` pins (`~/.cargo/git/checkouts/rune-*/`).
- The window can be anything from `MIN_SIZE` up. `SIZE` is how it opens.
- `tests/export.rs` drives the app with no window: `rt.elements()` gives each element's `rect` and
  the part of it that shows, `visible`, both `[x, y, width, height]`.
- `cargo run -- --snap out.png --scene export --size 480x360` draws a scene to a file; `--tree
  out.json` writes its elements instead. The scenes are in `src/lib.rs`.
- No `unwrap` or `expect` outside tests, and no new dependencies.
- Check with `cargo test --offline`. The dependencies are already built.
