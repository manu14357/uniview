<p align="center">
  <img src="https://img.shields.io/npm/v/univiewer?style=flat-square&color=blue" alt="npm version" />
  <img src="https://img.shields.io/npm/l/univiewer?style=flat-square" alt="license" />
  <img src="https://img.shields.io/github/stars/manu14357/uniview?style=flat-square" alt="stars" />
</p>

<h1 align="center">UniView</h1>
<p align="center">
  <strong>A file viewer for React</strong><br/>
  DWG, DXF, PDF, Word, Excel, images, email and text, in the browser, with no server.
</p>

<p align="center">
  <a href="https://manu14357.github.io/uniview/demo/">Live demo</a> ·
  <a href="https://manu14357.github.io/uniview/">Documentation</a> ·
  <a href="https://www.npmjs.com/package/univiewer">npm</a> ·
  <a href="https://github.com/manu14357/uniview/issues">Report a bug</a>
</p>

---

## Features

- **Fast CAD.** DWG (AutoCAD 2000 to 2018+) and DXF are read by a Rust engine compiled to
  WebAssembly ([caddyrust](https://github.com/manu14357/caddyrust)), in a worker,
  and drawn with WebGL2. Once the engine is loaded, most drawings open in well
  under a tenth of a second.
- **CAD tools.** Layer panel, model space and paper layouts, linetypes and
  lineweights, cursor coordinates, export to vector PDF, SVG or PNG.
- **CAD text in any script.** Japanese, Chinese, Korean and full-width text,
  which AutoCAD draws with SHX bigfonts, is shown with the system's fonts,
  on screen and in exports. Fit and aligned text is stretched as in AutoCAD.
- **Big files stay smooth.** PDF pages, spreadsheet cells and text lines are
  virtualised; only what is on screen is drawn.
- **Off the main thread.** CAD, PDF and spreadsheet parsing run in workers.
- **Safe by default.** HTML and email bodies render in a sandboxed frame with
  scripts and remote content blocked.
- **Loaded on demand.** Each renderer is its own chunk and loads the first time
  its format is opened.
- **Themes.** Light, dark, or following the operating system.

## Install

```bash
npm install univiewer
```

That is all you need. The CAD engine ships prebuilt as WebAssembly, so there
is no Rust toolchain or other build tool to install. React 18 or later is a
peer dependency.

SheetJS, which reads spreadsheets, is installed from its own CDN
(`cdn.sheetjs.com`) rather than the npm registry, as SheetJS publishes there.
Networks that allow only the npm registry need to allow that host too.

## Usage

UniView is one React component. Give it a file and a parent with a height;
it detects the format and shows the right viewer.

### A file the user picks

```tsx
import { useState } from 'react';
import { UniView, ACCEPTED_EXTENSIONS } from 'univiewer';
import 'univiewer/style.css';

export function FileViewer() {
  const [file, setFile] = useState<File | null>(null);

  return (
    <div>
      <input
        type="file"
        accept={ACCEPTED_EXTENSIONS.join(',')}
        onChange={(event) => setFile(event.target.files?.[0] ?? null)}
      />
      {/* The viewer fills its parent, so the parent needs a height. */}
      <div style={{ height: 600 }}>
        <UniView file={file} />
      </div>
    </div>
  );
}
```

Import `univiewer/style.css` once, anywhere in your app; the viewer has no
styles without it. Until a file is chosen, the viewer shows "No file selected".

### A file at a URL

```tsx
<div style={{ height: 600 }}>
  <UniView file="https://example.com/plans/level-2.dwg" />
</div>
```

The browser downloads the file with `fetch`, so it must be on the same site as
your app or served with CORS headers. When the URL does not end in the file's
name, as with an API route, pass `fileName`; it names downloads and helps
detect the format:

```tsx
<UniView file="/api/files/42" fileName="report.xlsx" />
```

### Bytes you already have

`file` also takes a `Blob`, an `ArrayBuffer` or a `Uint8Array`. Use it when
the request needs headers, such as a login token:

```tsx
import { useEffect, useState } from 'react';
import { UniView } from 'univiewer';
import 'univiewer/style.css';

export function PrivateReport({ token }: { token: string }) {
  const [bytes, setBytes] = useState<ArrayBuffer | null>(null);

  useEffect(() => {
    fetch('/api/reports/7', { headers: { Authorization: `Bearer ${token}` } })
      .then((response) => response.arrayBuffer())
      .then(setBytes);
  }, [token]);

  return (
    <div style={{ height: 600 }}>
      <UniView file={bytes} fileName="report.pdf" />
    </div>
  );
}
```

### Options

```tsx
<UniView
  file={file}
  theme="auto" // 'light' (default), 'dark', or 'auto' to follow the system
  toolbar // show the toolbar (default true)
  allowDownload={false} // hide the download button
  initialPage={3} // open a PDF, Word file or multi-page TIFF at page 3
  onLoad={(info) => console.log(`${info.fileName}: ${info.pageCount} pages in ${info.loadTimeMs} ms`)}
  onError={(error) => console.error(error.code, error.message)}
/>
```

Every prop is listed under [Props](#props).

## Supported formats

| Family | Formats | Built on |
|---|---|---|
| CAD | DWG, DXF | caddyrust (Rust → WebAssembly), WebGL2 |
| PDF | PDF | PDF.js, with selectable text and links |
| Word | DOCX | docx-preview |
| Spreadsheets | XLSX, XLSM, XLSB, XLS, ODS, CSV, TSV | SheetJS |
| Images | PNG, JPG, GIF, WebP, BMP, SVG, TIFF | the browser, UTIF for TIFF |
| Email | EML, MSG | postal-mime, msgreader |
| Web | HTML, HTM | sandboxed iframe |
| Text | TXT, LOG, MD, JSON, XML, YAML, INI, CONFIG, DAT, RTF | built in |

The format is detected from the file name, then the MIME type, then the
file's first bytes. Pass `format` to override it.

## Props

| Prop | Type | Default | Description |
|---|---|---|---|
| `file` | `File \| Blob \| ArrayBuffer \| Uint8Array \| string \| null` | | The file, its bytes, or a URL |
| `format` | `SupportedFormat` | detected | Force a format |
| `fileName` | `string` | | Name for detection and downloads when `file` has none |
| `theme` | `'light' \| 'dark' \| 'auto'` | `'light'` | Colour theme |
| `toolbar` | `boolean` | `true` | Show the toolbar |
| `allowDownload` | `boolean` | `true` | Show the download button |
| `initialPage` | `number` | `1` | First page to show, for PDF, Word and multi-page TIFF |
| `onLoad` | `(info: DocumentInfo) => void` | | The document is on screen |
| `onError` | `(error: ViewerError) => void` | | It could not be loaded |
| `onPageChange` | `(page: number) => void` | | The visible page (PDF, Word, TIFF) or sheet changed; 1-based |
| `onZoomChange` | `(zoom: number) => void` | | The zoom changed; 1 is 100 % |
| `className`, `style` | | | Applied to the root element |

### `DocumentInfo`

```ts
interface DocumentInfo {
  format: SupportedFormat;
  fileName: string;
  fileSize: number;
  pageCount: number;      // pages, sheets or CAD layouts
  title?: string;
  author?: string;
  pages?: string[];       // sheet or layout names
  layers?: CADLayer[];    // CAD: { name, color, visible }
  version?: string;       // CAD: for example "AC1032"
  loadTimeMs?: number;
}
```

### `ViewerError`

```ts
interface ViewerError {
  code: 'FETCH_FAILED' | 'UNKNOWN_FORMAT' | 'UNSUPPORTED_FORMAT' | 'PARSE_FAILED' | 'RENDER_FAILED' | 'WEBGL_UNAVAILABLE';
  message: string;
  format?: SupportedFormat;
  cause?: unknown;
}
```

### Other exports

| Export | Description |
|---|---|
| `detectFormat({ name, mime?, data, explicit? })` | The format UniView would pick, or `null` |
| `isSupportedFormat(value)` | Type guard for `SupportedFormat` |
| `formatFamily(format)` | `'cad'`, `'pdf'`, `'word'`, `'spreadsheet'`, `'image'`, `'email'`, `'html'` or `'text'` |
| `ACCEPTED_EXTENSIONS` | The extensions UniView opens, such as `'.dwg'`; `ACCEPTED_EXTENSIONS.join(',')` goes in an `<input type="file" accept>` |
| `preloadCad()` | Load the CAD viewer and engine before a drawing is opened; see [Faster first drawing](#faster-first-drawing) |
| `setCadEngineUrl(url)` | Load `cad_engine_bg.wasm` from your own URL, such as a CDN |

## Keyboard and mouse

| Input | Action |
|---|---|
| `+` / `-` | Zoom in / out |
| `0` | Fit to the view |
| `Page Up` / `Page Down` | Previous / next page |
| `Ctrl+F` | Find in text files |
| Wheel | Zoom at the cursor (CAD, images); `Ctrl`+wheel in PDF |
| Drag | Pan (CAD, images) |
| Double-click | Fit the drawing (CAD) |
| Arrow keys, `Tab`, `Enter` | Move the cell selection (spreadsheets) |

## Bundling notes

The package ships workers and the 7 MB CAD engine as separate files next to
its chunks, loaded with `new URL(..., import.meta.url)`. Vite, webpack 5,
Rollup and esbuild pick them up with no configuration. The engine is fetched
only when a DWG or DXF is opened.

### Faster first drawing

The first drawing also has to wait for the engine, about 2.3 MB compressed.
UniView loads it at the same time as the file. If people are likely to open a
drawing, load it before they do:

```tsx
import { useEffect } from 'react';
import { preloadCad } from 'univiewer';

useEffect(() => {
  preloadCad();
}, []);
```

`preloadCad` also warms the engine up in its worker, so the first drawing opens
about as fast as the next ones. Serve `.wasm` files compressed (gzip or Brotli)
and with a long cache lifetime; the file is 7 MB otherwise.

## CAD text and fonts

Drawings name SHX fonts that are not part of the drawing file. UniView draws
Latin text with a built-in stroke font in their place, and text in other
scripts (Japanese, Chinese, Korean, full-width) with the fonts installed on
the viewer's system, such as MS Gothic, Yu Gothic, Hiragino Sans or
Noto Sans CJK. SVG export keeps that text as text; PDF export places it as an
image over the vector drawing, as PDF's built-in fonts have no CJK glyphs.

## Upgrading from 1.x

2.0 is a rewrite. Its API is smaller:

- Import the stylesheet: `import 'univiewer/style.css'`. Tailwind is no longer
  needed.
- Removed: the hooks (`useViewer`, `useZoom`, `usePan`, `useFileLoader`,
  `useAnnotations`), the Zustand stores, `PluginSystem`, annotations, and
  the `layout`, `sidebar`, `annotations` and `initialZoom` props.
- `ViewerError.originalError` is now `cause`. `CADLayer` has `name`, `color`
  and `visible`.
- CAD rendering moved from Three.js and libredwg to caddyrust and a WebGL2
  renderer, which is much faster and adds layouts, linetypes and export.
- New formats: XLSB, ODS, TSV, GIF, EML, MSG, HTML and more text types.

## Development

```bash
npm install
npm run dev          # demo at http://localhost:3000
npm run check        # typecheck, lint, unit tests
npm run test:e2e     # opens every demo sample in Chromium
npm run build        # library into dist/
npm run build:demo   # demo into docs/demo/
```

The CAD engine is committed prebuilt in `src/renderers/cad/engine/`, so only
people who change it need Rust. It is built on
[caddyrust](https://github.com/manu14357/caddyrust), which has its own
repository, checked out next to this one as `../caddyrust`. To change the engine,
edit `cad-engine/` and run
`npm run build:engine`; this needs the `wasm32-unknown-unknown` target and
`wasm-bindgen-cli` 0.2.121. `cargo test --release` in `cad-engine/` runs its
tests. The text layout font `cad-engine/fonts/uv-metrics.ttf` is generated by
`python scripts/make-metrics-font.py` (needs fontTools).

The demo samples in `demo/public/samples/` are generated: `npm run samples`
writes the documents, and
`cargo run --release --example sample_drawing -- ../demo/public/samples`
in `cad-engine/` writes the floor plan DWG and DXF.

```
src/
  core/        UniView component, format detection, loading, types
  renderers/   cad, pdf, docx, sheet, image, email, text
  ui/          toolbar, panels, icons
  utils/       sanitising, text decoding, downloads
cad-engine/    Rust bridge to caddyrust, built to WebAssembly
demo/          the demo site
tests/         unit (Vitest) and e2e (Playwright) tests
```

## Browser support

Current Chrome, Edge, Firefox and Safari. CAD drawings need WebGL2; the viewer
reports `WEBGL_UNAVAILABLE` where it is turned off.

## License

[MIT](LICENSE) © [Manu](https://github.com/manu14357). Bundled third-party
code, including caddyrust (MPL-2.0), is listed in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
