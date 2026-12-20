# Third-party notices

UniView is MIT licensed (see `LICENSE`). It ships or loads the following
third-party software, each under its own license.

## CAD engine (`src/renderers/cad/engine`, built from `cad-engine/`)

The DWG and DXF engine is a WebAssembly build of a small bridge crate
(`cad-engine/`, MPL-2.0) around **caddyrust**.

### caddyrust

- Source of the version built into the engine: https://crates.io/crates/caddyrust/0.2.1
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

## PDF engine (`src/renderers/pdf/engine`, built from `src/renderers/pdf/rust`)

The engine is built from pagerust, our PDF library in
`src/renderers/pdf/pagerust`. pagerust started from **hayro**
(https://github.com/LaurenzV/hayro) by Laurenz Stampfl and The Hayro Authors, at
commit `80772de930e7ac87619d0313a3fed3b26afbbaf7`, and has been changed since.
Like hayro it is licensed under the MIT license or the Apache License 2.0
(https://www.apache.org/licenses/LICENSE-2.0), at your option:

> Copyright (c) The Hayro Authors
> Copyright (c) 2026 Manohar Choppa
>
> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the “Software”), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED “AS IS”, WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

hayro includes this NOTICE:

> The following parts of code have been adapted/translated from [PDFBox](https://github.com/apache/pdfbox), available
> under the Apache 2.0 license.
>  - The encoding maps for some of the standard fonts.
>  - The list of common dictionary keys.
>
> The following parts of code have been adapted/translated from [pdf.js](https://github.com/mozilla/pdf.js), available
> under the Apache 2.0 license:
> - The CalRGB and CalGray conversion code.
> - The flate decoder.
> - The implementation of AES, MD5, SHA and RC4.
>
> The following parts of code have been copied from the [png crate](https://github.com/image-rs/image-png), available under the Apache 2.0:
> - Decoding of PNG predictors.

The substitutes for the 14 standard fonts come from PDFium:

> Copyright 2014 PDFium Authors. All rights reserved.
>
> Redistribution and use in source and binary forms, with or without
> modification, are permitted provided that the following conditions are
> met:
>
>    * Redistributions of source code must retain the above copyright
> notice, this list of conditions and the following disclaimer.
>    * Redistributions in binary form must reproduce the above
> copyright notice, this list of conditions and the following disclaimer
> in the documentation and/or other materials provided with the
> distribution.
>    * Neither the name of Google Inc. nor the names of its
> contributors may be used to endorse or promote products derived from
> this software without specific prior written permission.
>
> THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
> "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
> LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
> A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
> OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
> SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
> LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
> DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
> THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
> (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
> OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

The predefined character maps come from Adobe's cmap-resources:

> Copyright 1990-2023 Adobe. All rights reserved.
>
> Redistribution and use in source and binary forms, with or without
> modification, are permitted provided that the following conditions are
> met:
>
> Redistributions of source code must retain the above copyright notice,
> this list of conditions and the following disclaimer.
>
> Redistributions in binary form must reproduce the above copyright
> notice, this list of conditions and the following disclaimer in the
> documentation and/or other materials provided with the distribution.
>
> Neither the name of Adobe nor the names of its contributors may be
> used to endorse or promote products derived from this software without
> specific prior written permission.
>
> THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
> "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
> LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
> A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
> HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
> SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
> LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
> DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
> THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
> (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
> OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

These Rust crates are compiled into the engine; `cargo tree` in
`src/renderers/pdf/rust` lists them all:

| Crate | Used for | License |
| --- | --- | --- |
| vello_cpu, vello_common, fearless_simd, kurbo, peniko, color, skrifa, read-fonts, font-types | drawing and fonts | MIT or Apache-2.0 |
| pic-scale, moxcms, pxfm | scaling pictures, colour profiles | BSD-3-Clause or Apache-2.0 |
| zune-jpeg, zune-core | JPEG | MIT, Apache-2.0 or Zlib |
| zlib-rs, brotli, brotli-decompressor, alloc-no-stdlib, alloc-stdlib | compressed data | Zlib (zlib-rs); BSD-3-Clause and MIT (brotli) |
| self_cell, ab_glyph_rasterizer | keeping files open, small text | Apache-2.0 |
| yoke, zerofrom | used by the drawing crates | Unicode-3.0 |
| the other helper crates (rustc-hash, siphasher, phf, phf_shared, smallvec, arrayvec, bitflags, bytemuck, memchr, png, flate2, fdeflate, miniz_oxide, simd-adler32, crc32fast, hashbrown, foldhash, num-traits, euclid, etagere, guillotiere, polycool, linebender_resource_handle, stable_deref_trait, thiserror, log, and others) | as above | MIT, Apache-2.0 or Zlib |
| wasm-bindgen, js-sys | the bridge to the browser | MIT or Apache-2.0 |

brotli, brotli-decompressor, alloc-no-stdlib and alloc-stdlib:

> Copyright (c) 2016 Dropbox, Inc.
> All rights reserved.
>
> Redistribution and use in source and binary forms, with or without modification, are permitted provided that the following conditions are met:
>
> 1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following disclaimer.
>
> 2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following disclaimer in the documentation and/or other materials provided with the distribution.
>
> 3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote products derived from this software without specific prior written permission.
>
> THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

brotli, for the parts taken from the original library:

> Copyright (c) 2009, 2010, 2013-2016 by the Brotli Authors.
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in
> all copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.  IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
> THE SOFTWARE.

## Word, Excel, PowerPoint, email and TIFF engines

Written for UniView (`src/renderers/word`, `sheet`, `slides`, `email` and `image`,
with the shared parts in `src/renderers/office`). These Rust crates are compiled
into them; `cargo tree` in `src/renderers` lists them all:

| Crate | Used by | License |
| --- | --- | --- |
| wasm-bindgen, js-sys, once_cell, futures-*, pin-project-lite, slab | all | MIT or Apache-2.0 (slab: MIT) |
| aes, cipher, sha1, sha2, md-5, digest and their helpers (hybrid-array, typenum, block-buffer, crypto-common, inout, cpubits, cfg-if) | Word, Excel, PowerPoint and email: files with a password | MIT or Apache-2.0 |
| miniz_oxide, adler2, simd-adler32 | Word, Excel, PowerPoint and TIFF: compressed data | MIT, Apache-2.0 or Zlib (adler2 also 0BSD; simd-adler32: MIT) |
| memchr | Word, Excel and PowerPoint: reading XML | Unlicense or MIT |
| unicode-bidi, unicode-segmentation | Word, Excel and PowerPoint: laying out text | MIT or Apache-2.0 |
| zune-jpeg, zune-core | TIFF, JPEG | MIT, Apache-2.0 or Zlib |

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
