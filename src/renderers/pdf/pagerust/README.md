# pagerust

Opens PDF files in Rust and WebAssembly: draws their pages, and reads their text
with positions, their links and their metadata.

- **Pure Rust**, no system libraries. It draws on the CPU with SIMD, in browsers
  too.
- **Made for files from strangers**: damaged files are repaired as well as
  possible, and limits on time and memory end what a hostile file tries.
- **Reads only.** It does not write or change PDF files, and it never runs the
  scripts in them.

It is the PDF engine of [UniView](https://github.com/manu14357/uniview).

## Crates

| Crate | What it does |
|---|---|
| [`pagerust`](pagerust) | Draws pages, reads text and links. Start here. |
| [`pagerust-interpret`](pagerust-interpret) | Runs the content of a page and passes what it draws to a `Device`. |
| [`pagerust-syntax`](pagerust-syntax) | Reads the structure of a file: objects, encryption, streams, pages. |
| [`pagerust-font`](pagerust-font), [`pagerust-cmap`](pagerust-cmap), [`pagerust-postscript`](pagerust-postscript) | Fonts and character codes. |
| [`pagerust-jpeg2000`](pagerust-jpeg2000), [`pagerust-jbig2`](pagerust-jbig2), [`pagerust-ccitt`](pagerust-ccitt) | Image formats; each works on its own. |

## Tests

```bash
cargo test --release --workspace
```

`tests/` draws the pages listed in `tests/pages.json` and compares them with
`tests/pages.lock`. `tests/tests/raster.rs` says how to accept a change.

## Origin and licence

pagerust started from [hayro](https://github.com/LaurenzV/hayro) by Laurenz
Stampfl and The Hayro Authors, and is developed on its own since.
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) has the details.

Licensed under either the Apache License, Version 2.0
([LICENSE-APACHE](LICENSE-APACHE)) or the MIT license
([LICENSE-MIT](LICENSE-MIT)), at your option.
