<p align="center">
  <img src="https://img.shields.io/npm/v/univiewer?style=flat-square&color=blue" alt="npm version" />
  <img src="https://img.shields.io/npm/l/univiewer?style=flat-square" alt="license" />
  <img src="https://img.shields.io/github/stars/manu14357/uniview?style=flat-square" alt="stars" />
</p>

<h1 align="center">UniView</h1>
<p align="center">
  <strong>Preview CAD models and documents in any React app.</strong><br/>
  3D CAD, DWG, PDF, Word, Excel, PowerPoint, images and email in one component.<br/>
  Its own Rust engines draw the first page in under 20 ms. Runs in the browser; nothing is uploaded.
</p>

<p align="center">
  <a href="https://manu14357.github.io/uniview/demo/">Live demo</a> ·
  <a href="https://manu14357.github.io/uniview/">Documentation</a> ·
  <a href="https://www.npmjs.com/package/univiewer">npm</a> ·
  <a href="https://github.com/manu14357/uniview/issues">Report a bug</a>
</p>

<p align="center">
  <a href="https://manu14357.github.io/uniview/demo/?file=nist-mtc-assembly.jt">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://manu14357.github.io/uniview/img/demo-dark.jpg" />
      <img src="https://manu14357.github.io/uniview/img/demo.jpg" width="840" alt="The UniView demo showing a JT assembly of 86 parts, with its parts tree open" />
    </picture>
  </a>
</p>

| Excel | PowerPoint |
|---|---|
| [![An Excel sheet with charts and sparklines](https://manu14357.github.io/uniview/img/excel.webp)](https://manu14357.github.io/uniview/demo/?file=sales-report.xlsx) | [![A slide with two charts](https://manu14357.github.io/uniview/img/powerpoint.webp)](https://manu14357.github.io/uniview/demo/?file=project-review.pptx) |
| **PDF** | **DWG and DXF** |
| [![The first page of a PDF](https://manu14357.github.io/uniview/img/pdf.webp)](https://manu14357.github.io/uniview/demo/?file=product-brief.pdf) | [![A floor plan](https://manu14357.github.io/uniview/img/dwg.webp)](https://manu14357.github.io/uniview/demo/?file=floor-plan.dwg) |

```tsx
import { UniView } from 'univiewer';
import 'univiewer/style.css';

<div style={{ height: 600 }}>
  <UniView file={fileOrUrl} />
</div>
```

## What it is for

People send CAD files and documents that most of their colleagues cannot open.
UniView shows them inside your app, with no CAD licence, desktop viewer,
plugin or conversion server.

- **Engineering, PLM and ERP portals**: preview the parts and assemblies that
  customers and suppliers upload, next to the order or the quote.
- **Support tools**: open the drawing, PDF, spreadsheet or email attached to a
  ticket in place.
- **Document management**: one preview pane for every file in the archive.
- **Internal tools**: files are read on the page, so confidential designs never
  go to a third-party viewer.

## Features

### Documents

- **PDF, Word, Excel and PowerPoint as they were made.** Fonts, tables, charts,
  SmartArt, sparklines, conditional formats and number formats are drawn as the
  file describes them. Text can be selected and copied, and links work.
- **The older files too.** DOC, XLS and PPT of Office 97 to 2003, XLSB, RTF and
  OpenDocument spreadsheets.
- **Files with a password.** PDF, Word, Excel and PowerPoint files open once the
  password is typed in.
- **Email.** EML, MSG, mailboxes and `winmail.dat`, with their pictures.
  Attachments open in the viewer.
- **Big files stay smooth.** PDF pages, spreadsheet cells and text lines are
  virtualised; files are read in workers.

### CAD

- **Native 3D files.** SolidWorks, Inventor, NX, Creo, CATIA V5, Solid Edge,
  Fusion 360, Rhino, FreeCAD, Onshape, eDrawings, Parasolid, ACIS, STEP, IGES,
  JT, glTF and OpenUSD, drawn with WebGL2.
- **Assemblies.** A parts tree to find, select, hide and show parts. Parts kept
  in other files are found with [`resolveFile`](#3d-assemblies).
- **3D tools.** Turn any way around the point under the cursor, or with a view
  cube and the arrow keys; pan and zoom, standard views, edges on or off, and the
  model's size in millimetres.
- **[Measuring](#measuring-a-3d-model).** The size of the model and of its holes at
  once, and the distance or angle between two edges, holes or faces that are clicked.
- **A part on its own.** A selected part or subassembly opens in a second panel
  beside the model, with its size. The edge between the two can be dragged, and
  the panel can be closed or switched off. Its buttons go to the assembly that
  the part is in, and bring the part to the middle of the model, where it shows
  through whatever hides it. Both panels use the same memory on the graphics
  card, so an assembly of any size opens in it at once.
- **A picture first.** CAD programs save a small picture in their files.
  [`previewImg`](#a-picture-instead-of-the-3d-model) shows it without loading the
  model, which opens with a click.
- **Models grow on the screen.** The first parts of a large model appear while
  the others are still being read. It can be turned and measured in the meantime.
- **2D drawings.** DWG (AutoCAD 2000 to 2018 and later) and DXF, read by
  [caddyrust](https://github.com/manu14357/caddyrust), and the drawings of
  SolidWorks (SLDDRW) and Inventor (IDW). Layers, model space, paper layouts and sheets, linetypes and
  lineweights, and export to vector PDF, SVG or PNG. Japanese, Chinese, Korean and full-width text is shown with the system's
  fonts.

### In your app

- **No other package.** UniView reads every format above with its own engines,
  written in Rust and compiled to WebAssembly. It installs no dependencies;
  React is a peer dependency.
- **Private and safe.** Files never leave the browser. HTML and email bodies
  render in a sandboxed frame with scripts and remote content blocked.
- **Loaded on demand.** Each viewer and engine is its own chunk, loaded the
  first time its format is opened, or [earlier if you ask](#faster-first-file).
- **Themes.** Light, dark, or following the operating system.

## Speed

From choosing a file until its first page is drawn, for the documents of the
demo:

| Format | First file | Next files |
|---|---|---|
| PDF | 17 ms | 14 ms |
| Word (DOCX) | 15 ms | 9 ms |
| Word 97 to 2003 (DOC) | 16 ms | 9 ms |
| Excel (XLSX) | 16 ms | 10 ms |
| PowerPoint (PPTX) | 14 ms | 9 ms |
| PowerPoint 97 to 2003 (PPT) | 14 ms | 8 ms |

These are medians on a laptop in Chromium, with the engine
[loaded before](#faster-first-file) and the file on the device. Larger documents
often stay under 20 ms as well; pages full of pictures and large scans take
longer.

A usual CAD part opens in about 20 to 40 ms once its engine is ready: Inventor
17 ms, glTF 19 ms, NX 21 ms, CATIA 24 ms and SolidWorks 30 ms in the demo.

Large models are drawn by several workers together. A 160 MB STEP file shows
its first parts after about 1.1 seconds and is complete after 1.7; a 260 MB
SolidWorks assembly of 10,000 components after about 0.4 and 4. A model keeps
all its parts while you turn, move or zoom it. Models of more than a million
triangles get simple versions of their parts after they are shown. While such a
model moves, a small part is drawn with one of them, which looks the same to about
a pixel. If the graphics card is too slow for that, the parts get simpler still,
until its pictures come in time; only when a picture then takes more than 100 ms
are the smallest parts left out. At rest, everything is drawn in full, a little per
frame, so that the next movement never has to wait for it: with that assembly a
turn starts after about 20 ms.

Models made of exact solids, such as Fusion, STEP and Parasolid files, are drawn
with their largest parts first, so that the whole can be recognised early.

A large model opens at once the second time; see
[Large models open faster the second time](#large-models-open-faster-the-second-time).
In our tests a 435 MB STEP file took 3 seconds, and then 0.3.

The toolbar shows how long the file took to open. For a 3D model, the time runs
until all of it is there.

### Very large files

UniView has no size limit of its own. Files from 64 MB on are read in pieces where
the format allows it, so the page does not need to hold them. What a browser can
take is the limit:

| Files | Largest file | In our tests |
| --- | --- | --- |
| STEP | what fits into 4 GB once it is packed; we expect about 5 GB | 2.2 GB: first parts after 11 s, complete after 17 s |
| Text, logs, JSON, XML | the memory of the device | 2.2 GB: 11 s |
| CSV and TSV | 2.1 GB as a table with up to 100 million rows; larger ones are shown as text | 2 GB: 5 s |
| SolidWorks, NX, JT, Inventor, Solid Edge, Fusion, USDZ, GLB | 2.1 GB of parts that are shown, whatever the size of the others | JT of 3 GB, of which 1.2 GB are shown: 6 s |
| Word, Excel and PowerPoint | the same: films and sounds in a document do not count | |
| TIFF and BigTIFF | any size: only the strips and tiles on the screen are read | 500 MB with small versions in it: 0.1 s |
| All other formats, such as PDF, DWG and CATIA | 2.1 GB | |

The formats in the fourth row list what is in a file and where. From 64 MB on, the
viewer reads that list first and then only what it shows: it leaves out saved
pictures, textures, the exact shapes in a JT file, and the history of a part. How
much that is depends on the file. In our test files, 10% of a USDZ file with
textures was needed, 40% of a Solid Edge file and of a JT assembly with exact
shapes, but nearly all of a JT file with meshes only and of most large SolidWorks,
NX and Fusion files. A download gets shorter as well if the server answers `Range`
requests; from another site, it also has to expose the header `Accept-Ranges`.
SolidWorks files since 2015, GLB and JT up to version 9 end at 4.3 GB. What is
shown has to fit into the 4 GB of an engine once it is unpacked.

A huge TIFF page without small versions of itself has to be read once to be shown
as a whole, which can take several seconds.

A file that is too large says so instead of a preview, and can still be downloaded.

## Desktop app

[`desktop/`](desktop/README.md) is UniView as an app for Windows and macOS: a
full file manager with pictures of your models, files and folders in tabs, two
panes, a search with conditions, copying and moving, undo, and the properties of
files. It changes, moves or deletes files only when you tell it to. "Open with
UniView" is in the Explorer and the Finder. Files are dragged from it into any other
program, an assembly also together with its parts.

- [Download for Windows](https://github.com/manu14357/uniview/releases/latest/download/UniView-Windows-Setup.exe) (10 and 11, 64-bit)
- [Download for macOS](https://github.com/manu14357/uniview/releases/latest/download/UniView-macOS.dmg) (12 or later, Apple and Intel)

The installers are not signed yet, so the system asks before the first start:
on Windows choose "More info" and "Run anyway"; on macOS open the app once, then
choose "Open Anyway" in System Settings, Privacy & Security.

## Install

```bash
npm install univiewer
```

That is all you need. The engines ship prebuilt as WebAssembly, so there is no
Rust toolchain or other build tool to install, and UniView installs no other
package. Your app brings React 18 or later. If it uses Vite, add
[one setting for the development server](#vites-development-server).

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

### In Next.js

UniView works in the App Router with no configuration. Import the styles in
your root layout, `app/layout.tsx`:

```tsx
import 'univiewer/style.css';
```

A page can then show a file from the `public` folder or from a route of yours:

```tsx
// app/drawing/page.tsx
import { UniView } from 'univiewer';

export default function DrawingPage() {
  return (
    <div style={{ height: '80vh' }}>
      <UniView file="/floor-plan.dwg" />
    </div>
  );
}
```

UniView is a client component: the server sends its frame, and the file is read
in the browser. To pass it functions such as `onLoad`, or a file that the user
picks, use it in a file of your own that starts with `'use client'`, as with
any client component. The same goes for the package's other exports, such as
`ACCEPTED_EXTENSIONS`.

```tsx
// app/viewer/page.tsx
'use client';

import { useState } from 'react';
import { UniView } from 'univiewer';

export default function ViewerPage() {
  const [file, setFile] = useState<File | null>(null);
  return (
    <main>
      <input type="file" accept=".dwg,.dxf" onChange={(event) => setFile(event.target.files?.[0] ?? null)} />
      <div style={{ height: '80vh' }}>
        <UniView file={file} onError={(error) => console.error(error.code, error.message)} />
      </div>
    </main>
  );
}
```

In the Pages Router, import the styles in `pages/_app.tsx` instead; the rest is
the same.

### Options

```tsx
<UniView
  file={file}
  theme="auto" // 'light' (default), 'dark', or 'auto' to follow the system
  toolbar // show the toolbar (default true)
  allowDownload={false} // hide the download button
  initialPage={3} // open a PDF, Word file, presentation or TIFF at page 3
  onLoad={(info) => console.log(`${info.fileName}: ${info.pageCount} pages in ${info.loadTimeMs} ms`)}
  onError={(error) => console.error(error.code, error.message)}
/>
```

Every prop is listed under [Props](#props).

### 3D assemblies

A SolidWorks, Inventor, CATIA, Creo or NX assembly often keeps its parts in
separate files. When the assembly needs one, UniView calls `resolveFile` with
the part's file name, without folders, and the full path the assembly stores
for it. Return a `File`, `Blob`, bytes or a URL, or a promise of one; return
nothing to show the assembly without that part.

```tsx
// files: everything the user picked or dropped, such as a whole folder
const byName = new Map(files.map((file) => [file.name.toLowerCase(), file]));

<UniView file={assemblyFile} resolveFile={(name) => byName.get(name.toLowerCase())} />

// or from your server
<UniView file={url} resolveFile={(name) => `/api/projects/42/files/${encodeURIComponent(name)}`} />
```

The assembly is shown as soon as its first parts are there, and grows while the
others are read. `resolveFile` is called for up to a dozen parts at the same time.

A large model in a single file grows in the same way, with nothing to set up.
Two things still appear in one go: a file that holds one single solid, and
anything that is read within about a tenth of a second. A model from a URL
starts to appear once its file is downloaded.

Parts that are not found are marked "not loaded" in the parts tree, and the
viewer lists the files it needs.

**Reading parts by their stored path.** An assembly stores each part's full
path from the computer that saved it, such as
`W:\Projects\Pump\Parts\impeller.ipt`. A web page may not read files by path,
but a server you run beside your files can. Projects get copied and archived,
so a stored path is often out of date while the part still sits beside the
assembly: look there too.

```tsx
<UniView
  file={assemblyUrl}
  resolveFile={(name, { path }) =>
    `/api/parts?assembly=${encodeURIComponent(assemblyPath)}&path=${encodeURIComponent(path)}`}
/>
```

```ts
// app/api/parts/route.ts (Next.js): only below folders you allow
import { readFile } from 'node:fs/promises';
import { basename, dirname, join, resolve } from 'node:path';

const ROOTS = ['D:\\Projects'];
const allowed = (file: string) => ROOTS.some((root) => resolve(file).startsWith(root + '\\'));

export async function GET(request: Request) {
  const query = new URL(request.url).searchParams;
  const stored = query.get('path') ?? '';
  const beside = join(dirname(query.get('assembly') ?? ''), basename(stored.replaceAll('\\', '/')));
  for (const file of [stored, beside]) {
    if (!allowed(file)) continue;
    const bytes = await readFile(file).catch(() => null);
    if (bytes) return new Response(bytes);
  }
  return new Response(null, { status: 404 });
}
```

The demo does this on its dev server (`npm run dev`): open an assembly and its
parts load from this computer with no question, even after the project moved,
because the dev server finds where the assembly was picked from (Windows
Recent items, or `recently-used.xbel` on Linux) and learns the new root from
the first part it finds. See `scripts/vite-local-files.ts`; it answers only
the demo page on this computer, and only for CAD files.

**When there is no `resolveFile`**, or it does not have a part, the viewer
offers to read the parts from the assembly's folder. A web page may read only
the files the user gives it, so the user chooses the folder once; the browser
asks for permission. From then on:

- Every assembly from that folder, or from folders below it, finds its parts
  by itself, without a question.
- In Chrome and Edge the folder is remembered for later visits. The browser may
  ask once more, with a single click, or not at all if the user allowed it on
  every visit.
- Only the files the assembly names are read: the folder first, then its
  subfolders, until they are found. Nothing is uploaded.

If your page opens files with `showOpenFilePicker` or takes them from a drop,
pass their handles to `setFileHandle`. When such a file is inside a granted
folder, its parts are looked for beside it first, so one grant of a whole
project or drive serves every assembly in it:

```ts
import { FILE_PICKER_TYPES, setFileHandle } from 'univiewer';

const [handle] = await window.showOpenFilePicker({ types: FILE_PICKER_TYPES });
setFileHandle(handle);
setFile(await handle.getFile());
```

### A picture instead of the 3D model

Most CAD programs save a small picture of a part or assembly in its file. For a
list of files or a first look, show that picture instead of the model:

```tsx
<UniView file={fileOrUrl} previewImg />
```

The cube icon in the toolbar opens the 3D model (without a toolbar it is on the
picture). Until then neither the whole file nor an engine is loaded: the picture
is found by reading a few small parts of the file, so its size makes little
difference. For a file on the user's computer that takes about 5 to 10 ms. From a
server it mostly takes one to four requests of together 100 to 300 KB, also for
files of a gigabyte.

Some formats, such as STEP and JT, never hold a picture. For a file without one,
up to 1 GB, the viewer reads the model and draws a picture of it, two files at a
time. That takes as long as opening the model: well under a second for most
files, and several seconds for one of some hundred megabytes, all of which has to
be read. Set `previewLimit` to allow less, for example `previewLimit={25e6}` for
people on a slow or paid connection; `0` draws none.

A larger model is drawn if the viewer has
[kept it](#large-models-open-faster-the-second-time) from the last time it was
open. Two kinds of files can be drawn although they are larger:

- JT files hold most shapes also in a coarse version, and only those are read:
  mostly 3 to 10 MB of a file of 60 to 250 MB, and never more than the limit.
- An assembly whose parts are in other files is drawn if `resolveFile`, or a
  folder that the user has granted before, gives all the parts that can be seen,
  up to 100 files and the same limit for all together. The user is not asked for a folder.

For your own cards or search results, `readPreview` gives you only the picture:

```tsx
import { readPreview } from 'univiewer';

const preview = await readPreview(fileOrUrl); // { blob, width, height } or null
if (preview) image.src = URL.createObjectURL(preview.blob);
```

It also works in Node.js, for example in a route of your server. Nothing is
stored, neither in the browser nor by `readPreview`.

| | |
|---|---|
| With a picture, if the program saved one | SolidWorks, Inventor, NX, Creo, CATIA V5, Solid Edge, Fusion 360, Rhino, FreeCAD, eDrawings |
| Never with a picture | STEP, IGES, JT, Parasolid, ACIS, glTF, OpenUSD, Onshape bundles, CGR |

- Not every file has one; NX files often have none, or an empty white one. The
  viewer then draws one, as for STEP. If it cannot, because too much would have
  to be read or parts of an assembly are not there, it says that there is no
  picture, with the same button.
- `readPreview` never draws: it returns `null` for a file without a picture.
  Node.js cannot look at the picture, so there it also returns white ones.
- The picture is as large as the program made it, from about 130 × 110 (CATIA)
  to 640 × 480 (SolidWorks), and shows the model as it was last saved.
- For a URL, only parts are downloaded if the server answers `Range` requests.
  Otherwise the download stops as soon as the picture is there, and in the viewer
  after 25 MB. A server that takes long to answer each request makes the most
  difference; the name of the file, as `fileName` or in the URL, saves one of them.
- Drawings and documents are not affected by `previewImg`.

### Measuring a 3D model

The ruler in the toolbar shows the length, width and height of the model, or of
the selected part, and the diameters of its main holes; they turn with it. A click
then measures an edge, a hole or a face, and a second one what is between the two:
the distance, also between the centres of holes, or the angle.

It measures the shape that is in the file: these are not the dimensions and
tolerances that its designer wrote on it. The numbers are exact to a few
thousandths of a millimetre for exact formats, such as STEP and SolidWorks. JT,
glTF and OpenUSD files hold triangles, so there a round shape is as round as they
make it. `allowMeasure={false}` leaves the ruler out.

### Dragging a file

`allowDrag` lets people take the file by its name in the toolbar and drop it on
another place of your app, such as an order or a stock item. The same works for
your own lists and cards:

```tsx
import { getDraggedFile, hasDraggedFile, setDraggedFile } from 'univiewer';

// a card of a file
<li draggable onDragStart={(e) => setDraggedFile(e.dataTransfer, file.url, file.name)}>{file.name}</li>

// where it can be dropped
<div
  onDragOver={(e) => hasDraggedFile(e.dataTransfer) && e.preventDefault()}
  onDrop={(e) => {
    const dropped = getDraggedFile(e.dataTransfer); // { name, url } or { name, file }, or null
    if (dropped) attach(dropped);
  }}
/>
```

In Chrome and Edge the file can also be dropped on the desktop or in a folder: the
browser then downloads it there, with the user's cookies. A web page cannot hand
a file to another program, such as a chat or a CAD program; the
[desktop app](#desktop-app) can.

## Supported formats

| Family | Formats | Built on |
|---|---|---|
| 3D CAD | SolidWorks (SLDPRT, SLDASM), Inventor (IPT, IAM), Siemens NX (PRT), Creo and Pro/ENGINEER (PRT, ASM), CATIA V5 (CATPart, CATProduct, CGR), Solid Edge (PAR, PSM, ASM), Fusion 360 (F3D, F3Z), Rhino (3DM), FreeCAD (FCStd), Onshape bundles, eDrawings (EPRT, EASM), Parasolid (X_T, X_B), ACIS (SAT, SAB), STEP (STEP, STP, STPZ), IGES (IGES, IGS), JT, glTF (GLB, GLTF), OpenUSD (USD, USDA, USDC, USDZ) | UniView's own Rust engines (→ WebAssembly), WebGL2 |
| 2D CAD | AutoCAD (DWG, DXF, DWT, DWS), SolidWorks drawings (SLDDRW), Inventor drawings (IDW) | caddyrust (Rust → WebAssembly) for AutoCAD files, UniView's own Rust engines (→ WebAssembly) for SolidWorks and Inventor, WebGL2 |
| PDF | PDF | UniView's own Rust engine (→ WebAssembly), with selectable text and links |
| Word | DOCX, DOCM, DOTX, DOTM, DOC, DOT | UniView's own Rust engine (→ WebAssembly), with selectable text and links |
| Presentations | PPTX, PPSX, PPTM, POTX, PPT, PPS | UniView's own Rust engine (→ WebAssembly): charts, SmartArt, EMF and WMF pictures, selectable text and links |
| Spreadsheets | XLSX, XLSM, XLSB, XLS, ODS, CSV, TSV | UniView's own Rust engine (→ WebAssembly) |
| Images | PNG, JPG, GIF, WebP, AVIF, BMP, ICO, SVG, TIFF | the browser; UniView's own Rust engine (→ WebAssembly) for TIFF |
| Email | EML, MSG, MBOX, EMLX, MHT, winmail.dat | UniView's own Rust engine (→ WebAssembly) |
| Web | HTML, HTM | sandboxed iframe |
| Text | TXT, LOG, MD, JSON, XML, YAML, INI, CONFIG, DAT, RTF | built in; UniView's own Rust engine (→ WebAssembly) for RTF |

Creo and NX both use `.prt`, and Creo and Solid Edge both use `.asm`; UniView
tells them apart by their bytes. Creo's numbered versions (`bolt.prt.3`) open
too.

A SolidWorks drawing (`.slddrw`) is shown as it was last saved, with all its
sheets; the parts and assemblies it was made from are not needed. This works for
files saved with SolidWorks 2008 and later. It has the views with their
dimensions and notes, sketches, bend lines and explode lines, and the logos.
Views that were saved shaded are shown shaded, with a light of the viewer's own.
Excel tables that are embedded in a sheet (`.xlsx`, as Excel 2007 and later keep
them) are drawn from their cells, without charts, pictures, table styles and
conditional formats. Other embedded objects are not shown.
The status bar says what of a sheet could not be read, if there is anything. Of
older files, and of drawings that were saved without their views or notes, only
the saved preview picture is shown.

An Inventor drawing (`.idw`) is shown as it was last saved too, with its sheets,
views, dimensions, notes, hatches, logos and the shading of views; the models are
not needed. It was tested with files of Inventor 2010 to 2027, but there were none
of 2011, 2013, 2015 and 2026 to test with. The status bar says how many objects of
a sheet could not be read, if there are any. Of files of Inventor 2009 and before
only the saved preview picture is shown. Presentations (`.ipn`) are not shown.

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
| `allowMeasure` | `boolean` | `true` | 3D models: show the button to [measure](#measuring-a-3d-model) |
| `allowDrag` | `boolean` | `false` | Let people [drag the file](#dragging-a-file) by its name in the toolbar |
| `allowReport` | `boolean` | `true` | Offer a link to report a problem when a file cannot be shown. It opens a new issue on UniView's GitHub page, without the name or content of the file |
| `previewImg` | `boolean` | `false` | 3D parts and assemblies: show the picture saved in the file, or one drawn from the model, with an icon in the toolbar that opens the model; see [A picture instead of the 3D model](#a-picture-instead-of-the-3d-model) |
| `previewLimit` | `number` | 1 GB | With `previewImg`: how many bytes may be read to draw a picture of a model whose file holds none |
| `initialPage` | `number` | `1` | First page to show, for PDF, Word, PowerPoint and multi-page TIFF |
| `resolveFile` | `(fileName: string, part: { path: string }) => FileSource \| null \| undefined \| Promise<...>` | | 3D assemblies: gives a part file by its name, without folders, or by the path the assembly stores; see [3D assemblies](#3d-assemblies) |
| `onLoad` | `(info: DocumentInfo) => void` | | The document is on screen |
| `onError` | `(error: ViewerError) => void` | | It could not be loaded |
| `onPageChange` | `(page: number) => void` | | The visible page (PDF, Word, PowerPoint, TIFF) or sheet changed; 1-based |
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
  preview?: 'picture' | 'drawn' | 'none'; // with previewImg, until the 3D model is opened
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
| `formatFamily(format)` | `'model'` (3D), `'cad'` (2D), `'pdf'`, `'word'`, `'slides'`, `'spreadsheet'`, `'image'`, `'email'`, `'html'` or `'text'` |
| `readPreview(file, { signal? })` | The picture saved in a 3D part or assembly as `{ blob, width, height }`, or `null`; see [A picture instead of the 3D model](#a-picture-instead-of-the-3d-model) |
| `setDraggedFile(dataTransfer, file, name?)`, `hasDraggedFile(dataTransfer)`, `getDraggedFile(dataTransfer)` | Drag files from your own lists, and take them where they are dropped; see [Dragging a file](#dragging-a-file) |
| `ACCEPTED_EXTENSIONS` | The extensions UniView opens, such as `'.dwg'`; `ACCEPTED_EXTENSIONS.join(',')` goes in an `<input type="file" accept>` |
| `FILE_PICKER_TYPES` | The same for `showOpenFilePicker({ types: FILE_PICKER_TYPES })`. Chrome takes no extension with `_` there, so Parasolid files (`.x_t`) are found under "All files" |
| `preloadModel(extension?)` | Load the 3D viewer, and the engine of a format such as `'sldprt'`, before a model is opened; see [Faster first file](#faster-first-file) |
| `preloadCad(format?)` | Load the 2D CAD viewer and engine before a drawing is opened; `preloadCad('slddrw')` for SolidWorks and `preloadCad('idw')` for Inventor drawings |
| `preloadPdf()`, `preloadWord()`, `preloadSheet()`, `preloadSlides()`, `preloadEmail()`, `preloadImage(format?)` | The same for the other formats; `preloadImage('tiff')` also loads the TIFF engine |
| `setModelEngineBase(url)` | Load the 3D engines (`step_bg.wasm`, `nx_bg.wasm` and so on) from your own folder, such as a CDN; `null` goes back to the bundled copies |
| `setDocumentEngineBase(url)` | The same for the document engines (`pdf_bg.wasm`, `word_bg.wasm`, `sheet_bg.wasm`, `slides_bg.wasm`, `email_bg.wasm`, `tiff_bg.wasm`) |
| `setModelCacheLimit(bytes)`, `clearModelCache()` | How much of the opened 3D models stays on the user's device, and removing it; see [Large models open faster the second time](#large-models-open-faster-the-second-time) |
| `setCadFonts(fonts)` | Draw DWG and DXF text with your own AutoCAD `.shx` fonts; see [CAD text and fonts](#cad-text-and-fonts) |
| `setCadEngineUrl(url)` | Load `cad_engine_bg.wasm` from your own URL, such as a CDN. `slddrw_bg.wasm` and `idw_bg.wasm` are then loaded from the same folder |
| `setFileHandle(handle)` | Tell UniView where an opened file is (a `FileSystemFileHandle`), so an assembly finds its parts in a folder the user granted; see [3D assemblies](#3d-assemblies) |

## Keyboard and mouse

| Input | Action |
|---|---|
| `+` / `-` | Zoom in / out |
| `0` | Fit to the view |
| `Page Up` / `Page Down` | Previous / next page |
| `Ctrl+F` | Find in text files |
| Wheel | Zoom at the cursor (CAD, 3D, images); `Ctrl`+wheel in PDF |
| Drag | Turn around the point under the cursor (3D); pan (2D CAD, images) |
| Right or middle drag, `Shift`+drag | Pan (3D) |
| Click | Select a part, and show it in a panel of its own (3D) |
| Ruler, then click | Measure an edge, a hole or a face; a second click measures between the two (3D). `Esc` clears, and then ends it |
| View cube | Click a side, edge or corner to look from there; drag it to turn (3D) |
| Arrow keys, `Shift`+arrow keys | Turn, pan (3D) |
| `F` / `Home` / `Esc` | Go to the selected part / first view / close the part (3D) |
| Double-click | Fit the drawing or model (CAD, 3D) |
| Arrow keys, `Tab`, `Enter` | Move the cell selection (spreadsheets) |
| Arrow keys | Move over a zoomed image |

## Bundling notes

The package ships workers and engines as separate files next to its chunks,
loaded with `new URL(..., import.meta.url)`. Vite, webpack 5, Rollup,
esbuild and Next.js pick them up in a build with no configuration. Only
[Vite's development server](#vites-development-server) needs one setting. Each
engine is fetched only when its format is opened:

| Engine | Size | Compressed |
|---|---|---|
| Each 3D format | 0.2 to 0.8 MB | 0.06 to 0.3 MB |
| DWG and DXF | 7.5 MB | 2.4 MB |
| SolidWorks drawings | 0.8 MB | 0.3 MB |
| PDF | 4.9 MB | 2.0 MB |
| Word and RTF | 2.2 MB | 0.9 MB |
| Excel and CSV | 2.4 MB | 0.9 MB |
| PowerPoint | 1.6 MB | 0.6 MB |
| TIFF | 0.5 MB | 0.2 MB |
| Email | 0.3 MB | 0.1 MB |

Serve `.wasm` files compressed (gzip or Brotli) and with a long cache lifetime.

### Vite's development server

While you develop, Vite bundles packages again, without the files next to them.
The viewer then says that an engine failed to start. Tell Vite to leave the
package as it is:

```ts
// vite.config.ts
export default defineConfig({
  optimizeDeps: {
    exclude: ['univiewer'],
    include: ['react-dom', 'react/jsx-runtime'],
  },
});
```

`vite build` does not need this.

### Faster first file

The first file of a format also has to wait for its engine. UniView loads it at
the same time as the file. If you know what people are likely to open, load it
before they do, for example once the page is idle or when the pointer is on a
file in a list:

```tsx
import { useEffect } from 'react';
import { preloadModel, preloadPdf, preloadWord } from 'univiewer';

useEffect(() => {
  preloadPdf();           // the PDF viewer and engine
  preloadWord();          // Word, with the fonts documents use most
  preloadModel('sldprt'); // the 3D viewer and the SolidWorks engine
}, []);
```

Each of them warms its engine up in a worker, so the first file opens about as
fast as the next ones. Load only what your users open: each engine is a
download of its own. `preloadModel()` with no extension loads only the 3D viewer.
They return promises and do nothing during server rendering.

### Large models open faster the second time

UniView keeps 3D models that took a while to open in the browser's storage on
the user's device (IndexedDB). When the same file is opened again, it is neither
read nor downloaded. This needs no setup, and also works for the parts of an
assembly.

- **A file the user picks** is recognised by its name, size and date.
- **A URL** is asked for as usual, and the download stops when the server's
  `ETag` or `Last-Modified` header names the version that is kept. A server on
  another domain has to list `ETag` in `Access-Control-Expose-Headers`.
  Without these headers nothing is kept.
- **Bytes** (`ArrayBuffer`, `Uint8Array`, `Blob`) are not kept.
- A response with `Cache-Control: no-store` is never kept. Use it for models that
  may not stay on the device.

At most 2 GB are kept, and the models that were not opened for the longest time go
first.

```tsx
import { clearModelCache, setModelCacheLimit } from 'univiewer';

setModelCacheLimit(500_000_000); // in bytes; 0 keeps nothing
await clearModelCache(); // for example when the user signs out
```

### Hosting the engines yourself

To serve the engines from a CDN or another folder, copy the `.wasm` files there
and point UniView at them before the first file is opened:

```ts
import { setCadEngineUrl, setDocumentEngineBase, setModelEngineBase } from 'univiewer';

const base = 'https://cdn.example.com/uniview/engines/';
setDocumentEngineBase(base); // pdf_bg.wasm, word_bg.wasm, sheet_bg.wasm, ...
setModelEngineBase(base); // step_bg.wasm, nx_bg.wasm, ...
setCadEngineUrl(`${base}cad_engine_bg.wasm`); // DWG and DXF; slddrw_bg.wasm and idw_bg.wasm are looked for next to it
```

## CAD text and fonts

DWG and DXF files name SHX fonts that are not part of the file. For the ones
used most (`txt`, `monotxt`, `romans`, `romand`, `romant` and `simplex`)
UniView has letters of its own, close to the originals in shape and width.
Other SHX fonts get a general stroke font. Centred and right-aligned text in
those fonts sits where AutoCAD puts it.

If you have the `.shx` files, UniView can use them. Name them before the first
drawing is opened:

```ts
import { setCadFonts } from 'univiewer';

setCadFonts({
  'romant.shx': '/fonts/romant.shx', // a URL, loaded when a drawing asks for it
  'isocp.shx': isocpFile, // or a Blob, File or ArrayBuffer
});
```

A font that cannot be loaded is reported in the console, and the built-in
letters are used. AutoCAD's fonts belong to Autodesk, so check that you may
serve them. Big fonts (SHX files for Asian scripts) are not supported.

Text in other scripts (Japanese, Chinese, Korean, full-width) is drawn with the
fonts installed on the viewer's system, such as MS Gothic, Yu Gothic, Hiragino
Sans or Noto Sans CJK. SVG export keeps that text as text; PDF export places it as an
image over the vector drawing, as PDF's built-in fonts have no CJK glyphs.

## Upgrading

### From 2.0 or 2.1

There is nothing to change: your code works as it is.

- PDF, Word, Excel, email, TIFF and PDF export now use UniView's own engines.
  The packages they used before are no longer installed.
- New formats: PPTX, PPT and their variants, DOC, DOCM, DOTX, MBOX, AVIF and
  ICO. RTF is shown as a document instead of as text.
- `formatFamily` can also return `'slides'`.
- New: `FILE_PICKER_TYPES`, `setDocumentEngineBase`, and `preloadPdf`,
  `preloadWord`, `preloadSheet`, `preloadSlides`, `preloadEmail` and
  `preloadImage`.

### From 1.x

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
npm run build:document-engines  # rebuild the document engines (needs Rust)
npm run build:model-engines     # rebuild the 3D engines (needs Rust)
npm run build:engine            # rebuild the DWG and DXF engine (needs Rust)
npm run build        # library into dist/
npm run build:demo   # demo into docs/demo/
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
tests/         unit (Vitest) and e2e (Playwright) tests
```

## Browser support

Current Chrome, Edge, Firefox and Safari; the tests run in Chromium, Firefox
and WebKit. Safari has to be 16.4 and Firefox 114 or later, the first ones with
all that the engines need in their workers. 3D models and CAD drawings need
WebGL2; the viewer reports `WEBGL_UNAVAILABLE` where it is turned off.

## License

[MIT](LICENSE) © [Manohar Choppa](https://github.com/manu14357). Bundled third-party code, including caddyrust (MPL-2.0), is
listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

The demo and the documentation site show format logos from
[Simple Icons](https://simpleicons.org/) (CC0). Product names and logos are
trademarks of their owners; UniView is not affiliated with them.
