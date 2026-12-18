# Third-party notices

UniView is MIT licensed (see `LICENSE`). It ships or loads the following
third-party software, each under its own license.

## CAD engine (`src/renderers/cad/engine`, built from `cad-engine/`)

The DWG and DXF engine is a WebAssembly build of a small bridge crate
(`cad-engine/`, MPL-2.0) around **caddyrust**.

### caddyrust

- Source of the version built into the engine: https://crates.io/crates/caddyrust/0.1.0
  (repository: https://github.com/manu14357/caddyrust)
- Copyright: Hakan AK and contributors (original library), Manohar Choppa (changes)
- License: Mozilla Public License 2.0, https://mozilla.org/MPL/2.0/

caddyrust is a modified version of a library written by Hakan AK and
contributors, changed to open drawings faster. The MPL-2.0 applies to its files,
changed ones included.

The DWG reader and writer include code ported from **ACadSharp**:

> Copyright (c) 2021 Albert Domenech
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all
> copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.

### Rust crates compiled into the engine

| Crate | License |
| --- | --- |
| wasm-bindgen, js-sys, image, png, gif, flate2, fdeflate, dlmalloc, crc32fast, earcut, half, hashbrown, indexmap, bitflags, bumpalo, ttf-parser, fontdue, thiserror, anyhow, once_cell, num-traits, itoa, weezl, web-time, futures-* | MIT or Apache-2.0 |
| encoding_rs | (Apache-2.0 or MIT) and BSD-3-Clause |
| tiff, nom, phf, oem_cp, libm, color_quant, core_maths, simd-adler32, slab, fax | MIT |
| miniz_oxide, zune-core, zune-jpeg, bytemuck | MIT, Apache-2.0 or Zlib |
| foldhash, zlib-rs | Zlib |
| moxcms, pxfm | BSD-3-Clause or Apache-2.0 |
| zerocopy | BSD-2-Clause, Apache-2.0 or MIT |
| memchr, byteorder | Unlicense or MIT |
| ryu | Apache-2.0 or BSL-1.0 |
| adler2 | 0BSD, MIT or Apache-2.0 |

`cargo metadata` in `cad-engine/` lists the exact versions.

## Parasolid reader (`src/renderers/model/parasolid/rust`)

The lists of Parasolid node types and their fields (`src/layouts.txt`) follow
`records/base.rs` of **cadmpeg-parasolid** 0.7.8
(https://github.com/cadmpeg/cadmpeg), licensed under the Apache License 2.0,
https://www.apache.org/licenses/LICENSE-2.0. They were rewritten into a table of
our own; no other code was taken.

## 3D engines (`src/renderers/model/*/engine`, built from `src/renderers/model/`)

Each 3D format has its own small WebAssembly engine, written for UniView. The
readers are our own code. These Rust crates are compiled into one or more of
them:

| Crate | Used by | License |
| --- | --- | --- |
| wasm-bindgen, js-sys | every engine | MIT or Apache-2.0 |
| miniz_oxide, adler2 | zip and zlib in many formats | MIT, Apache-2.0 or Zlib (adler2 also 0BSD) |
| zune-inflate | Inventor, SolidWorks | MIT, Apache-2.0 or Zlib |
| ruzstd, twox-hash | Inventor, Fusion 360 | MIT |
| spade, robust | Creo | MIT or Apache-2.0 |
| lzma-rust2 | JT | Apache-2.0 |
| draco-core | glTF (Draco meshes) | Apache-2.0 |
| serde, serde_json, itoa, memchr | glTF | MIT or Apache-2.0 (memchr: Unlicense or MIT) |
| hsf-core | eDrawings | Apache-2.0 |
| cadmpeg-core, cadmpeg-ir, cadmpeg-tessellate, cadmpeg-container, cadmpeg-parasolid, cadmpeg-codec-rhino, cadmpeg-codec-sldprt, cadmpeg-derive | the fallback engines for Rhino and SolidWorks files without a stored display shape | Apache-2.0 |
| the helper crates these pull in (hashbrown, indexmap, smallvec, flate2, crc32fast, sha1, sha2, digest, base64, roxmltree, xmlparser, rmp, libm, num-traits, bytemuck, thiserror, typed-path, and others) | as above | MIT, Apache-2.0, Zlib or Unlicense; see `cargo tree` |

The Apache License 2.0 is at https://www.apache.org/licenses/LICENSE-2.0.
`cargo tree --workspace -e normal --target wasm32-unknown-unknown -f "{p} {l}"`
in `src/renderers/model/` lists every crate with its exact version and license.

hsf-core includes this NOTICE:

> hsf-core
> Copyright 2026 hsf-core contributors
>
> Licensed under the Apache License, Version 2.0. See LICENSE.
> This is an independent HSF parser, not an official HOOPS SDK component.
> Third-party dependencies retain their respective license terms.

The 3D samples in the demo whose names start with `nist-` are test models of
the US National Institute of Standards and Technology (NIST), which are in the
public domain.

## JavaScript dependencies

These are installed from npm alongside UniView and loaded on demand.

| Package | Used for | License |
| --- | --- | --- |
| pdfjs-dist (Mozilla PDF.js) | PDF rendering | Apache-2.0 |
| docx-preview | Word documents | Apache-2.0 |
| xlsx (SheetJS Community Edition) | Spreadsheets | Apache-2.0 |
| @kenjiuno/msgreader | Outlook `.msg` email | Apache-2.0 |
| postal-mime | `.eml` email | MIT-0 |
| jspdf | Vector PDF export of drawings | MIT |
| utif | TIFF images | MIT |

Their license texts ship with the packages in `node_modules`.

## Format logos

The format logos in the demo and on the documentation site come from
**Simple Icons** (https://simpleicons.org), released under CC0 1.0. Product
names and logos are trademarks of their owners; UniView is not affiliated with
them.
