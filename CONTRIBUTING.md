# Contributing to UniView

Thank you for your interest in contributing to UniView! This guide will help you get started.

## Getting Started

1. **Fork** the repository on GitHub
2. **Clone** your fork locally:
   ```bash
   git clone https://github.com/<your-username>/uniview.git
   cd uniview
   ```
3. **Install** dependencies:
   ```bash
   npm install
   ```
4. **Create a branch** for your work:
   ```bash
   git checkout -b feat/your-feature-name
   ```

## Development

Start the demo dev server:

```bash
npm run dev
```

This runs the demo app at `http://localhost:3000` with hot reload.

You need Node.js 20.19 or later (CI uses 22). Rust is needed only to change
an engine; see below.

### Project Structure

- `src/core/` — the `UniView` component, format detection, loading, types
- `src/renderers/` — one renderer per format family: `model` (3D), `cad` (2D), `pdf`, `word`, `slides`, `sheet`, `image`, `email`, `text`
- `src/renderers/office/` — Rust crates the Word, Excel and PowerPoint engines share
- `src/renderers/model/<format>/` — one folder per 3D format: `index.ts` (extensions, MIME types, detection), `rust/` (the engine's source) and `engine/` (its build output)
- `src/preview/` — finds the picture a CAD program saved in a 3D file, for `previewImg` and `readPreview`; plain TypeScript, no engine
- `src/ui/` — toolbar, loading and error panels, icons
- `src/utils/` — text decoding, downloads
- `cad-engine/` — the Rust bridge to caddyrust, built to WebAssembly with `npm run build:engine`
- `demo/` — the demo site
- `tests/unit/` — Vitest tests; `tests/e2e/` — Playwright tests

### The 3D engines

Each 3D format has its own small engine, written in Rust in
`src/renderers/model/<format>/rust/` and built to WebAssembly in the `engine/`
folder next to it. The build output is committed, so only people who change an
engine need Rust. With the tools listed under the 2D engine below:

```bash
npm run build:model-engines                  # every 3D engine
node scripts/build-model-engines.mjs step nx # only these
```

Commit the rebuilt `engine/` files with the Rust change. To add a 3D format,
add a folder like the others, list it in `src/renderers/model/formats.ts` and
`src/renderers/model/engineUrls.ts`, and add its format to
`src/core/types.ts`.

An engine shows a large model while it still reads it: it calls `scene.look()`
in its loop over the parts, and the shared crate sends what is new from time to
time. Once `look()` was called, a node keeps its name, parent, placement and
colour, and no node may be removed; nodes and meshes may be added, and nodes
shown or hidden. So add the whole tree first and the meshes after it.
A reader that knows its nodes only at the end sets `is_draft`, adds nodes that
stand in for them, and calls `start_nodes_again()` before it adds the real ones.
`tests/unit/looks.test.ts` checks for every format that a model that grew is the
same as one read in one go.

Of a file from 64 MB on, an engine only gets what it reads. `needs` in the
format's `index.ts` matches the names of these streams, or files in an archive;
change it when the engine reads another one. `src/core/needed/` makes a smaller
file of the same kind with them, so the engine does not notice.

Where making the meshes takes most of the time, make the largest first:
`largest_first` in the `brep` crate gives the order, and `reorder_meshes` tells
the scene about it if its nodes have their mesh numbers already.

Opened models are kept in the browser (`shared/remembered.ts`). They are read
again when an engine's `.wasm` changes; the dev server notices that when it
starts. Raise `LAYOUT` there when you change what a `ModelScene` holds.

### The document engines

Word, Excel, PowerPoint, email and TIFF each have an engine in
`src/renderers/<viewer>/rust/`, built to WebAssembly in the `engine/` folder next
to it. They are one Rust workspace. The build output is committed. With the tools
listed under the 2D engine below:

```bash
cd src/renderers && cargo test --workspace           # their own tests
node scripts/build-document-engines.mjs word slides  # in the root folder; no names: all of them
```

Commit the rebuilt `engine/` files with the Rust change. While the page is idle,
a preloaded engine opens a small built-in file a few times, so that the browser
has optimised it before the first real one. Those files come from
`scripts/make-warm-up*.mjs` and `scripts/make-samples.mjs`.

### The PDF engine

The PDF viewer draws with our own engine. Its library, pagerust, is in
`src/renderers/pdf/pagerust/`: a Rust workspace that opens files, draws pages,
and reads text and links. `src/renderers/pdf/rust/` is the thin bridge to the
viewer, built to WebAssembly in `src/renderers/pdf/engine/`. The build output is
committed. To change the engine, with the tools listed under the 2D engine
below:

```bash
cd src/renderers/pdf/pagerust && cargo test --release --workspace
node scripts/build-document-engines.mjs pdf   # in the root folder
```

`pagerust/tests/` draws real pages and compares them with
`pagerust/tests/pages.lock`; the top of `tests/tests/raster.rs` says how to
accept a change. Commit the rebuilt `engine/` files with the Rust change.

### The 2D CAD engine

The engine in `cad-engine/` is Rust: a thin bridge from caddyrust to the
viewer, built to WebAssembly. caddyrust has a
[repository](https://github.com/manu14357/caddyrust) of its own; Cargo downloads
it from [crates.io](https://crates.io/crates/caddyrust), in the version named in
`cad-engine/Cargo.toml`. The engine's build output is committed in
`src/renderers/cad/engine/`, so everyone else, CI and npm users included, gets
it without Rust.

To change it:

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.121
npm run build:engine                    # rebuilds src/renderers/cad/engine/
cd cad-engine && cargo test --release   # the engine's own tests
```

Set `UNIVIEW_RUST_TOOLCHAIN` to pick a toolchain, for example
`stable-x86_64-pc-windows-gnu` on Windows without Visual Studio. Commit the
rebuilt files in `src/renderers/cad/engine/` with the Rust change.

The build notes the Rust sources of the engine in `engine/sources.sha256`, as
the builds of all engines do, and `npm test` compares them. When the test "was
built from the present Rust sources" fails, build the engines it names again:
some of them share code. The compiler replaces the folders of your computer
in the engines with short names, and a test looks for any that are left.
On GitHub, `rust.yml` runs the Rust tests of all engines.

To move to a newer caddyrust, publish it, put its version in
`cad-engine/Cargo.toml`, run `npm run build:engine`, and commit `Cargo.toml`,
`Cargo.lock` and the rebuilt engine together.

To try caddyrust changes before publishing them, point the build at a local
checkout next to this repository with `cad-engine/.cargo/config.toml`, which git
ignores:

```toml
[patch.crates-io]
caddyrust = { path = "../../caddyrust" }
```

The local version number has to match the one in `cad-engine/Cargo.toml`. While
that file exists, Cargo drops caddyrust's `source` line from `Cargo.lock`.
Delete the file and run `git checkout cad-engine/Cargo.lock` before committing.

Text the built-in stroke font cannot draw (Japanese, Chinese, Korean,
full-width) is laid out with `cad-engine/fonts/uv-metrics.ttf` and drawn by
the browser (`src/renderers/cad/labels.ts`). That font is generated:
`python scripts/make-metrics-font.py` (needs `pip install fonttools`).

`src/fonts.rs` picks the font of each text style: a file of the app
(`setCadFonts`), read by `src/shx.rs`, or a stand-in. `txt` and `monotxt` use
`src/renderers/cad/solidworks/rust/src/letters.txt`, and `romans` and its like
`cad-engine/fonts/simplex.txt`. `src/align.rs` moves centred and right-aligned
text to where AutoCAD puts it, so check it when you change a letter. Do not add
AutoCAD's own `.shx` files.

`cad-engine/assets/` holds the small drawings the engine warms up on before
the first file is opened. They are generated too:
`cargo run --release --example warm_up_drawing -- assets` in `cad-engine/`.

### The SolidWorks drawing engine

`src/renderers/cad/solidworks/rust/` reads `.slddrw` files for the 2D viewer. It
belongs to the workspace of the 3D engines and uses the SolidWorks reader there:
its file containers, and what it knows of display data for the shaded views. The build output in `src/renderers/cad/solidworks/engine/`
is committed:

```bash
cd src/renderers/model && cargo test -p uniview-slddrw
node scripts/build-model-engines.mjs slddrw   # in the root folder
```

The tests write a drawing of their own (`src/sample.rs`) as each version of
SolidWorks keeps it; one of them is the demo sample `plate.slddrw`. After a change to it, run them once with `WRITE_SAMPLE=1`.
`src/letters.txt` has the strokes of the letters that stand in for SHX fonts;
the engines for DWG files and Inventor drawings use them, too.

### The Inventor drawing engine

`src/renderers/cad/inventor/rust/` reads `.idw` files for the 2D viewer. It is a
workspace of its own, and takes the files that read the container and its
segments from the reader for Inventor parts (`src/renderers/model/inventor/rust`)
and the letters and the writer of PNG files from the SolidWorks drawing engine: after a change to one of
these, build this engine as well. The build output in
`src/renderers/cad/inventor/engine/` is committed:

```bash
cd src/renderers/cad/inventor/rust && cargo test
node scripts/build-model-engines.mjs idw   # in the root folder
```

A sheet has three segments. `...SMSegment` lists the objects on it in the order
they are drawn, each with its place and a group of nodes; the groups of views and
of the title block are in `...DLSegment`. The nodes are lines, curves, texts and
triangles, and lists beside them say the layer, the weight, the dashes and whether
they are visible. Whatever is not known is counted and shown as a note, never
left out in silence. The tests write a drawing of their own (`src/sample.rs`),
which is also the demo sample `bracket.idw`; `WRITE_SAMPLE=1` writes it again.

### Samples

The demo samples in `demo/public/samples/` are generated: `npm run samples`
writes the documents, and
`cargo run --release --example sample_drawing -- ../demo/public/samples` in
`cad-engine/` writes the floor plan DWG and DXF. The `nist-*` 3D models are
test models by NIST, in the public domain. Do not add real customer drawings,
models or documents; generate what a test needs, or use files whose licence
allows it.

## Code Style

- **TypeScript strict mode** — no `any`; type every value
- **Prettier** for formatting — run `npm run format`
- **ESLint** for linting — run `npm run lint`
- Renderers are loaded with `import()`, one chunk per format family, at the same time as the file
- Heavy parsing (CAD, PDF, spreadsheets) runs in Web Workers
- Styles are plain CSS scoped under `.uv-root` in `src/styles.css`, themed with `--uv-*` variables

## Branch Naming

| Prefix | Use Case |
|--------|----------|
| `feat/` | New feature |
| `fix/` | Bug fix |
| `docs/` | Documentation only |
| `refactor/` | Code refactoring |
| `test/` | Adding or updating tests |

## Commit Messages

Use clear, descriptive commit messages:

```
feat: add STEP file renderer plugin
fix: resolve DWG layer toggle crash on empty layers
docs: add the onZoomChange prop to the props table
```

## Pull Requests

1. Ensure your code passes type checking, linting and the tests:
   ```bash
   npm run check      # typecheck, lint, unit tests
   npm run test:e2e   # opens every demo sample in Chromium, Firefox and WebKit;
                      # for one of them, add: -- --project=chromium
   ```
2. Add or update tests for your changes
3. Update documentation if you changed the public API
4. Keep PRs focused — one feature or fix per PR
5. Fill out the PR description explaining what changed and why

## Releasing

A release starts with a new version in `package.json`, in a pull request:

```bash
npm version minor --no-git-tag-version   # or patch, major
```

Once it is merged into `main`, `.github/workflows/release.yml` tests it,
publishes it to npm and creates the tag and the GitHub release. Merges that keep
the version do not release anything. npm has to trust that workflow: on
npmjs.com, in the package's settings under Trusted publishing, with the
repository, the file name `release.yml` and `npm publish` as an allowed action.

## Adding a New Renderer

To add support for a new file format:

1. Add the format to `SupportedFormat` in `src/core/types.ts`
2. Map it to a family, extensions and MIME types in `src/core/formats.ts`
3. For a new family, create `src/renderers/<family>/` with a component taking
   `RendererProps`, and add it to the renderer table in `src/core/UniView.tsx`
4. Add a unit test, and a sample to the demo if it helps
5. Update the README

## Reporting Issues

- Check existing issues before opening a new one
- Include browser, OS, and UniView version
- For rendering bugs, include the file format and a minimal reproduction
- For CAD issues, note the format and the version of the program that saved the file (for example SolidWorks 2022, or AutoCAD 2018 DWG)

## License

By contributing, you agree that your contributions will be licensed under the [MIT License](LICENSE).
