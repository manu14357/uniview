<p align="center">
  <a href="https://www.npmjs.com/package/univiewer"><img src="https://img.shields.io/npm/v/univiewer?style=flat-square&color=blue" alt="npm version" /></a>
  <a href="https://www.npmjs.com/package/univiewer"><img src="https://img.shields.io/npm/d18m/univiewer?style=flat-square&label=total%20npm%20downloads&color=brightgreen" alt="total npm downloads" /></a>
  <img src="https://img.shields.io/npm/l/univiewer?style=flat-square" alt="license" />
  <img src="https://img.shields.io/github/stars/manu14357/uniview?style=flat-square" alt="stars" />
</p>

<h1 align="center">UniView</h1>
<p align="center">
  <strong>See what is in CAD models, drawings and documents, without the programs that made them.</strong><br/>
  A free desktop app for Windows and macOS, and a React component for your own app.<br/>
  Its own Rust engines draw the first page in under 20 ms. Nothing is uploaded.
</p>

<p align="center">
  <a href="https://manu14357.github.io/uniview/">Website</a> ·
  <a href="https://manu14357.github.io/uniview/docs/">Documentation</a> ·
  <a href="https://manu14357.github.io/uniview/demo/">Live demo</a> ·
  <a href="https://www.npmjs.com/package/univiewer">npm</a> ·
  <a href="https://github.com/manu14357/uniview/issues">Report a bug</a>
</p>

<p align="center">
  <a href="https://manu14357.github.io/uniview/demo/?file=nist-mtc-assembly.jt">
    <img src="https://manu14357.github.io/uniview/img/demo.jpg" width="840" alt="The UniView demo showing a JT assembly of 86 parts, with its parts tree open" />
  </a>
</p>

UniView reads SolidWorks, Inventor, NX, Creo, CATIA, STEP and more, DWG and DXF, PDF,
Word, Excel, PowerPoint, images and email. There are two ways to use it:

| | For whom | Start here |
|---|---|---|
| **Desktop app** | Everybody who gets such files: a full, fast file manager that shows what is in them | [Download](#desktop-app) · [Guide](https://manu14357.github.io/uniview/docs/app-start.html) |
| **React library** | Developers who want to show such files in a portal, a ticket system or an archive | [Install](#react-library) · [Getting started](https://manu14357.github.io/uniview/docs/getting-started.html) |

## Desktop app

- [Download for Windows](https://github.com/manu14357/uniview/releases/latest/download/UniView-Windows-Setup.exe) (10 and 11, 64-bit)
- [Download for macOS](https://github.com/manu14357/uniview/releases/latest/download/UniView-macOS.dmg) (12 or later, Apple and Intel)

A file manager with pictures of your models, folders and files in tabs, two panes, a
search with conditions, copying and moving with undo, archives that open like folders,
and the properties of files. Assemblies find their parts by themselves. It changes,
moves or deletes files only when you tell it to. Every feature is on the
[page of the app](https://manu14357.github.io/uniview/desktop.html).

The installers are not signed with a certificate yet, so the system asks before the first
start: on Windows choose "More info" and "Run anyway"; on macOS open the app once, then
choose "Open Anyway" in System Settings, Privacy & Security. The source is in
[`desktop/`](desktop/README.md).

## React library

```bash
npm install univiewer
```

```tsx
import { UniView } from 'univiewer';
import 'univiewer/style.css';

<div style={{ height: 600 }}>
  <UniView file={fileOrUrl} />
</div>
```

That is all: the engines ship prebuilt as WebAssembly, and no other package is installed.
Your app brings React 18 or later. `file` is a `File`, a `Blob`, bytes or a URL; the
format is found by itself. The viewer fills its parent, so the parent needs a height. If
your app uses Vite, its development server needs
[one setting](https://manu14357.github.io/uniview/docs/bundlers.html#vite).

- **Documents as they were made**, with fonts, charts and tables, text that can be
  selected, and files with a password.
- **3D models** to turn, [measure](https://manu14357.github.io/uniview/docs/measuring.html) and take apart, also
  [assemblies whose parts are in other files](https://manu14357.github.io/uniview/docs/assemblies.html).
- **Drawings** with layers, layouts and export to PDF, SVG and PNG.
- **Pictures for lists**: [the small picture saved in a CAD file](https://manu14357.github.io/uniview/docs/pictures.html),
  without loading the model.
- **Private and safe.** Files never leave the browser. HTML and email bodies render in a
  sandboxed frame with scripts and remote content blocked.
- **Loaded on demand.** Each viewer and engine is a file of its own, loaded the first time
  its format is opened, or [earlier if you ask](https://manu14357.github.io/uniview/docs/speed.html#preload).

| To read about | Page |
|---|---|
| Next.js, a file that the user picks | [Getting started](https://manu14357.github.io/uniview/docs/getting-started.html) |
| URLs, other sites, login tokens, bytes | [Opening files](https://manu14357.github.io/uniview/docs/opening-files.html) |
| Everything that can be set | [Props](https://manu14357.github.io/uniview/docs/props.html) |
| What `onLoad` and `onError` tell, and all other exports | [Document info and exports](https://manu14357.github.io/uniview/docs/document-info.html) |
| Vite, hosting the engines, Content Security Policy | [Bundlers and hosting](https://manu14357.github.io/uniview/docs/bundlers.html) |
| Colours and size | [Styling](https://manu14357.github.io/uniview/docs/styling.html) |
| Browsers, and what UniView does not do | [Browsers and limits](https://manu14357.github.io/uniview/docs/browsers-and-limits.html) |
| Coming from 1.x or 2.0 | [Upgrading](https://manu14357.github.io/uniview/docs/upgrading.html) |

## Formats

| Family | Formats | Built on |
|---|---|---|
| 3D CAD | SolidWorks (SLDPRT, SLDASM), Inventor (IPT, IAM), Siemens NX (PRT), Creo and Pro/ENGINEER (PRT, ASM), CATIA V5 (CATPart, CATProduct, CGR), Solid Edge (PAR, PSM, ASM), Fusion 360 (F3D, F3Z), Rhino (3DM), FreeCAD (FCStd), Onshape bundles, eDrawings (EPRT, EASM), Parasolid (X_T, X_B), ACIS (SAT, SAB), STEP (STEP, STP, STPZ), IGES (IGES, IGS), JT, glTF (GLB, GLTF), STL, OBJ, 3MF, OpenUSD (USD, USDA, USDC, USDZ) | UniView's own Rust engines (→ WebAssembly), WebGL2 |
| 2D CAD | AutoCAD (DWG, DXF, DWT, DWS), SolidWorks drawings (SLDDRW), Inventor drawings (IDW) | caddyrust (Rust → WebAssembly) for AutoCAD files, UniView's own Rust engines (→ WebAssembly) for SolidWorks and Inventor, WebGL2 |
| PDF | PDF | UniView's own Rust engine (→ WebAssembly), with selectable text and links |
| Word | DOCX, DOCM, DOTX, DOTM, DOC, DOT | UniView's own Rust engine (→ WebAssembly), with selectable text and links |
| Presentations | PPTX, PPSX, PPTM, POTX, PPT, PPS | UniView's own Rust engine (→ WebAssembly): charts, SmartArt, EMF and WMF pictures, selectable text and links |
| Spreadsheets | XLSX, XLSM, XLSB, XLS, ODS, CSV, TSV | UniView's own Rust engine (→ WebAssembly) |
| Images | PNG, JPG, GIF, WebP, AVIF, BMP, ICO, SVG, TIFF | the browser; UniView's own Rust engine (→ WebAssembly) for TIFF |
| Email | EML, MSG, MBOX, EMLX, MHT, winmail.dat | UniView's own Rust engine (→ WebAssembly) |
| Web | HTML, HTM | sandboxed iframe |
| Text | TXT, LOG, MD, JSON, XML, YAML, INI, CONFIG, DAT, RTF | built in; UniView's own Rust engine (→ WebAssembly) for RTF |

What is shown of each, and what is not, is in the [list of formats](https://manu14357.github.io/uniview/formats.html), and for
[drawings](https://manu14357.github.io/uniview/docs/drawings.html) and [documents](https://manu14357.github.io/uniview/docs/office-and-mail.html)
on pages of their own.

## Speed

From choosing a file until its first page is drawn, for the documents of the demo:

| Format | First file | Next files |
|---|---|---|
| PDF | 17 ms | 14 ms |
| Word (DOCX) | 15 ms | 9 ms |
| Excel (XLSX) | 16 ms | 10 ms |
| PowerPoint (PPTX) | 14 ms | 9 ms |

These are medians on a laptop in Chromium, with the engine loaded before and the file on
the device. Pages full of pictures and large scans take longer. A usual CAD part opens in
about 20 to 40 ms once its engine is ready. Large models grow on the screen: a STEP file
of 160 MB shows its first parts after about 1.1 seconds and is complete after 1.7. Files of
several gigabytes, and how models open at once the second time, are under
[Speed and large files](https://manu14357.github.io/uniview/docs/speed.html).

## Development

```bash
npm install
npm run dev          # demo at http://localhost:3000
npm run check        # typecheck, lint, unit tests
npm run test:e2e     # opens every demo sample in Chromium
npm run build:document-engines  # rebuild the document engines (needs Rust)
npm run build:model-engines     # rebuild the 3D engines (needs Rust)
npm run build:engine            # rebuild the DWG and DXF engine (needs Rust)
npm run build        # library into dist/
npm run build:demo   # demo into docs/demo/
npm run build:site   # website and documentation from site/ into docs/
```

The engines are committed prebuilt, so only people who change them need Rust,
with the `wasm32-unknown-unknown` target and `wasm-bindgen-cli` 0.2.121.
[CONTRIBUTING.md](CONTRIBUTING.md) has the details.

| Engines | Source | Rebuild |
|---|---|---|
| PDF, Word, Excel, PowerPoint, email, TIFF | `src/renderers/<viewer>/rust/`, and what the Office formats share in `src/renderers/office/` | `npm run build:document-engines`, or `node scripts/build-document-engines.mjs word pdf` for some |
| 3D | `src/renderers/model/<format>/rust/` | `npm run build:model-engines`, or `node scripts/build-model-engines.mjs step nx` for some |
| DWG and DXF | `cad-engine/` | `npm run build:engine` |
| SolidWorks drawings | `src/renderers/cad/solidworks/rust/` | `node scripts/build-model-engines.mjs slddrw` |
| Inventor drawings | `src/renderers/cad/inventor/rust/` | `node scripts/build-model-engines.mjs idw` |

The DWG and DXF engine is built on
[caddyrust](https://github.com/manu14357/caddyrust), which Cargo downloads from
crates.io. Its text layout font `cad-engine/fonts/uv-metrics.ttf` is generated by
`python scripts/make-metrics-font.py` (needs fontTools).

The demo samples in `demo/public/samples/` are generated: `npm run samples`
writes the documents, and
`cargo run --release --example sample_drawing -- ../demo/public/samples`
in `cad-engine/` writes the floor plan DWG and DXF. `plate.slddrw` and
`bracket.idw` are written by the tests of the engines for SolidWorks and Inventor
drawings. The `nist-*` 3D models are
test models by NIST, in the public domain.

```
src/
  core/        UniView component, format detection, loading, types
  renderers/   model (3D, one folder per format), cad, pdf, word, slides, sheet, image, email, text;
               office (Rust shared by the Office engines), pages and shared (used by several viewers)
  ui/          toolbar, panels, icons
  utils/       text decoding, downloads
cad-engine/    Rust bridge to caddyrust, built to WebAssembly
demo/          the demo site
desktop/       the desktop app
site/          the website and the documentation
tests/         unit (Vitest) and e2e (Playwright) tests
```

## Browser support

Current Chrome, Edge, Firefox (114 or later) and Safari (16.4 or later); the tests run in
Chromium, Firefox and WebKit. 3D models and drawings need WebGL2.

## License

[MIT](LICENSE) © [Manohar Choppa](https://github.com/manu14357). Bundled third-party code, including caddyrust (MPL-2.0), is
listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

The demo and the documentation site show format logos from
[Simple Icons](https://simpleicons.org/) (CC0). Product names and logos are
trademarks of their owners; UniView is not affiliated with them.
