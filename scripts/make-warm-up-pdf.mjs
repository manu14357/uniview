#!/usr/bin/env node
/**
 * Make src/renderers/pdf/warmUpFile.ts: the PDF file that the engine draws
 * before the first real one comes, so that the browser has optimised the engine
 * by then. It has what most files have: an embedded TrueType font, compressed
 * streams and objects, a photo, a transparent picture, gradients, clips and
 * transparency. Everything in it is made here.
 *
 *   node scripts/make-warm-up-pdf.mjs
 */
import { writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { deflateSync } from 'node:zlib';

/** A noisy picture, 64 by 64, as a browser saves it with a quality of 0.6. */
const PHOTO =
  '/9j/4AAQSkZJRgABAQAAAQABAAD/4gHYSUNDX1BST0ZJTEUAAQEAAAHIAAAAAAQwAABtbnRyUkdCIFhZWiAH4AABAAEAAAAAAABhY3NwAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAQAA9tYAAQAAAADTLQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAlkZXNjAAAA8AAAACRyWFlaAAABFAAAABRnWFlaAAABKAAAABRiWFlaAAABPAAAABR3dHB0AAABUAAAABRyVFJDAAABZAAAAChnVFJDAAABZAAAAChiVFJDAAABZAAAAChjcHJ0AAABjAAAADxtbHVjAAAAAAAAAAEAAAAMZW5VUwAAAAgAAAAcAHMAUgBHAEJYWVogAAAAAAAAb6IAADj1AAADkFhZWiAAAAAAAABimQAAt4UAABjaWFlaIAAAAAAAACSgAAAPhAAAts9YWVogAAAAAAAA9tYAAQAAAADTLXBhcmEAAAAAAAQAAAACZmYAAPKnAAANWQAAE9AAAApbAAAAAAAAAABtbHVjAAAAAAAAAAEAAAAMZW5VUwAAACAAAAAcAEcAbwBvAGcAbABlACAASQBuAGMALgAgADIAMAAxADb/2wBDAA0JCgsKCA0LCgsODg0PEyAVExISEyccHhcgLikxMC4pLSwzOko+MzZGNywtQFdBRkxOUlNSMj5aYVpQYEpRUk//2wBDAQ4ODhMREyYVFSZPNS01T09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT09PT0//wAARCABAAEADASIAAhEBAxEB/8QAGQAAAwEBAQAAAAAAAAAAAAAABAUGAAMB/8QAIRAAAgMBAAMBAAMBAAAAAAAAAQIAAwQxBREhQRIiUUL/xAAZAQACAwEAAAAAAAAAAAAAAAAEBQABAwL/xAAfEQABBQEBAQEBAQAAAAAAAAABAAIDBBESBRRBITH/2gAMAwEAAhEDEQA/AHFN6ATy7aijsnm3MqdgGjyLfQDMI6OpnPWETMCfaNyk9E4LpVjJptrM3YRn0MfUM+QNCQCi6aRVma1PkOXSir0SXq0sB2a3ewHYI6r0U/h84Qs0qgv3oB+RbftVj8Ik/o8ix+e4Out2YfYSyljUmtwGR2BMr6WA5F1ud2PJVX0KZwXErHkuOzyFLfqGR+BTtWFyeRlRgYAfI/z+PX58hy41UcmUt78R9GXkdFTLZWVeQHRS3+GVmihBFtudSeSRWFL3rYOQpZsrseQijAxYH1KCrCpPIyz+PUevYmsl3kICpOZHaUqO0MewjPepMlab3JjLPcwEj6+DF1U8oyO0qqq0oB2a3eqqfsnW2Mq9gGnyDf7B20+inE1VsLMT/R5BSeiDrrDHsmm2OzdnfPcxI7C/kDQkHxGaRVme9YeupAB9ktTeyie27WUd/II+t0U/g80Qs0ofP45vQPqHLiKr8EoqcaBR/Wa2hAOTl13o/wAXMNoQs0qV0Z2EW25mJ5KrRUvuDLkVm4IRHZ5CT2/UMjsCnasDMeRln8cwA+R/nwKf+YcmRFHBM5b34jaMuDoqbOMqvPkB0UN7Mq76V9fkW3UL/L8lR2Dun/Fd71uRyF//2Q==';

const be = (bytes, value) => Array.from({ length: bytes }, (_, i) => Math.floor(value / 256 ** (bytes - 1 - i)) & 255);
const signed = (value) => be(2, value & 0xffff);

/** A letter: an outer and an inner outline with curves, different for each code. */
function glyph(code) {
  const [width, height] = [420 + ((code * 37) % 260), 480 + ((code * 53) % 260)];
  const ring = (x, y, w, h, turn) => {
    const points = [[0, 0.25, 1], [0, 0, 0], [0.3, 0, 1], [0.7, 0, 1], [1, 0, 0], [1, 0.3, 1], [1, 0.75, 1], [1, 1, 0], [0.6, 1, 1], [0.2, 1, 1], [0, 1, 0], [0, 0.8, 1]];
    const placed = points.map(([px, py, on]) => [Math.round(x + px * w), Math.round(y + py * h), on]);
    return turn ? placed.reverse() : placed;
  };
  const stem = 70 + (code % 5) * 8;
  const outlines = [ring(40, 0, width, height, true), ring(40 + stem, stem, width - 2 * stem, height - 2 * stem, false)];
  const points = outlines.flat();
  const ends = outlines.map((_, i) => outlines.slice(0, i + 1).flat().length - 1);
  let [lastX, lastY] = [0, 0];
  const xs = points.flatMap(([x]) => { const d = signed(x - lastX); lastX = x; return d; });
  const ys = points.flatMap(([, y]) => { const d = signed(y - lastY); lastY = y; return d; });
  const bytes = [...signed(outlines.length), ...signed(40), ...signed(0), ...signed(40 + width), ...signed(height), ...ends.flatMap(signed), 0, 0, ...points.map((p) => p[2]), ...xs, ...ys];
  while (bytes.length % 4) bytes.push(0);
  return { bytes, advance: width + 80 };
}

/** A font with the characters 32 to 126. */
function trueType() {
  const glyphs = [{ bytes: [], advance: 500 }, { bytes: [], advance: 300 }];
  for (let code = 33; code < 127; code++) glyphs.push(glyph(code));
  const offsets = [0];
  for (const { bytes } of glyphs) offsets.push(offsets[offsets.length - 1] + bytes.length);
  const count = glyphs.length;
  const segment = [...be(2, 4), ...be(2, 32), ...be(2, 0), ...be(2, 4), ...be(2, 4), ...be(2, 1), ...be(2, 0), ...be(2, 126), ...be(2, 0xffff), ...be(2, 0), ...be(2, 32), ...be(2, 0xffff), ...signed(1 - 32), ...be(2, 1), ...be(2, 0), ...be(2, 0)];
  const tables = {
    cmap: [...be(2, 0), ...be(2, 1), ...be(2, 3), ...be(2, 1), ...be(4, 12), ...segment],
    glyf: glyphs.flatMap((g) => g.bytes),
    head: [...be(4, 0x10000), ...be(4, 0x10000), ...be(4, 0), ...be(4, 0x5f0f3cf5), ...be(2, 3), ...be(2, 1000), ...be(8, 0), ...be(8, 0), ...signed(0), ...signed(-200), ...signed(900), ...signed(800), ...be(2, 0), ...be(2, 8), ...be(2, 2), ...be(2, 1), ...be(2, 0)],
    hhea: [...be(4, 0x10000), ...signed(800), ...signed(-200), ...be(2, 0), ...be(2, 900), ...be(2, 0), ...be(2, 0), ...be(2, 900), ...be(2, 1), ...be(2, 0), ...be(2, 0), ...be(8, 0), ...be(2, 0), ...be(2, count)],
    hmtx: glyphs.flatMap((g) => [...be(2, g.advance), ...be(2, 40)]),
    loca: offsets.flatMap((at) => be(4, at)),
    maxp: [...be(4, 0x10000), ...be(2, count), ...be(2, 24), ...be(2, 2), ...be(22, 0)],
  };
  const names = Object.keys(tables);
  let at = 12 + 16 * names.length;
  const directory = [];
  const body = [];
  for (const name of names) {
    const bytes = tables[name];
    directory.push(...Buffer.from(name), ...be(4, 0), ...be(4, at), ...be(4, bytes.length));
    while (bytes.length % 4) bytes.push(0);
    for (const byte of bytes) body.push(byte);
    at += bytes.length;
  }
  return { file: Buffer.from([...be(4, 0x10000), ...be(2, names.length), ...be(2, 64), ...be(2, 2), ...be(2, names.length * 16 - 64), ...directory, ...body]), widths: glyphs.slice(1).map((g) => g.advance) };
}

const objects = [];
const add = (text) => objects.push(Buffer.from(text, 'latin1'));
const stream = (dictionary, data, packed = true) => {
  const bytes = packed ? deflateSync(data, { level: 9 }) : data;
  const filter = packed ? '/Filter /FlateDecode ' : '';
  objects.push(Buffer.concat([Buffer.from(`<< ${dictionary} ${filter}/Length ${bytes.length} >>\nstream\n`), bytes, Buffer.from('\nendstream')]));
};

const sentence = 'The quick brown fox jumps over the lazy dog, 1234567890 times. ';
const text = [];
for (let i = 0; i < 46; i++) {
  text.push(`BT /F${[1, 1, 2, 3][i % 4]} ${9 + (i % 3)} Tf 1 0 0 1 40 ${800 - i * 13} Tm ${i % 5 ? '0 g' : '0.1 0.3 0.6 rg'} [(${sentence}) -20 (${sentence.slice(0, 40)})] TJ ET`);
}
const content = [
  '0.95 0.97 1 rg 30 770 535 40 re f 0.2 0.4 0.8 RG 0.5 w',
  ...Array.from({ length: 24 }, (_, i) => `40 ${200 - i * 6} m 300 ${200 - i * 6} l S`),
  '[3 2] 0 d 40 60 250 130 re S [] 0 d 2 J 1 j 1.5 w 320 60 m 400 200 450 20 550 180 c S',
  ...text,
  'q 320 60 100 70 re W n /S1 sh Q q 430 60 100 70 re W* n /S2 sh Q',
  'q 100 0 0 100 330 140 cm /I1 Do Q q 90 10 -10 90 440 140 cm /I2 Do Q q 60 0 0 60 60 80 cm /I3 Do Q',
  'q /G1 gs 1 0.6 0 rg 300 100 m 380 100 380 200 300 200 c h f /X1 Do Q',
].join('\n');

const { file: font, widths } = trueType();
const pixels = (n, make) => Buffer.from(Array.from({ length: n * n }, (_, i) => make(i % n, Math.floor(i / n))).flat());
/** With the filter of PNG that most programs use: differences to the row above. */
const predicted = (data, stride) => Buffer.concat(Array.from({ length: data.length / stride }, (_, y) => Buffer.from([2, ...Array.from({ length: stride }, (_, x) => (data[y * stride + x] - (y ? data[(y - 1) * stride + x] : 0)) & 255)])));
const gradient = (from, to) => `<< /FunctionType 2 /Domain [0 1] /C0 [${from}] /C1 [${to}] /N 1 >>`;

add('<< /Type /Catalog /Pages 2 0 R >>');
add('<< /Type /Pages /Kids [3 0 R] /Count 1 >>');
add(`<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R /Resources << /Font << /F1 5 0 R /F2 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >> /F3 << /Type /Font /Subtype /Type1 /BaseFont /Times-Roman >> >>
  /XObject << /I1 8 0 R /I2 9 0 R /I3 11 0 R /X1 12 0 R >> /ExtGState << /G1 << /ca 0.5 /BM /Multiply >> >>
  /Shading << /S1 << /ShadingType 2 /ColorSpace /DeviceRGB /Coords [320 60 420 130] /Function ${gradient('0.2 0.5 0.9', '1 1 1')} /Extend [true true] >>
  /S2 << /ShadingType 3 /ColorSpace /DeviceRGB /Coords [480 95 0 480 95 60] /Function ${gradient('1 0.8 0.2', '0.6 0.1 0.1')} /Extend [true true] >> >> >> >>`);
stream('', Buffer.from(content));
add(`<< /Type /Font /Subtype /TrueType /BaseFont /ABCDEF+UniViewWarm /Encoding /WinAnsiEncoding /FirstChar 32 /LastChar 126 /Widths [${widths.join(' ')}] /FontDescriptor 6 0 R >>`);
add('<< /Type /FontDescriptor /FontName /ABCDEF+UniViewWarm /Flags 32 /FontBBox [0 -200 900 800] /ItalicAngle 0 /Ascent 800 /Descent -200 /CapHeight 700 /StemV 80 /FontFile2 7 0 R >>');
stream(`/Length1 ${font.length}`, font);
stream('/Type /XObject /Subtype /Image /Width 64 /Height 64 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode', Buffer.from(PHOTO, 'base64'), false);
const wave = pixels(96, (x, y) => [x * 2, 255 - y * 2, (x + y) & 63]);
stream('/Type /XObject /Subtype /Image /Width 96 /Height 96 /ColorSpace /DeviceRGB /BitsPerComponent 8 /SMask 10 0 R /DecodeParms << /Predictor 15 /Colors 3 /BitsPerComponent 8 /Columns 96 >>', predicted(wave, 288));
stream('/Type /XObject /Subtype /Image /Width 96 /Height 96 /ColorSpace /DeviceGray /BitsPerComponent 8', pixels(96, (x, y) => [Math.max(0, 255 - Math.abs(x - 48) * 3 - Math.abs(y - 48) * 3)]));
stream('/Type /XObject /Subtype /Image /Width 256 /Height 256 /ImageMask true /BitsPerComponent 1', Buffer.from(Array.from({ length: 256 * 32 }, (_, i) => (i * 37) & 255)));
stream('/Type /XObject /Subtype /Form /BBox [0 0 595 842] /Group << /S /Transparency /I true >>', Buffer.from('0 0.5 0.3 rg 340 90 60 60 re f 0.8 0 0.2 rg 360 110 60 60 re f'));

const chunks = [Buffer.from('%PDF-1.5\n%\xe2\xe3\xcf\xd3\n', 'latin1')];
let at = chunks[0].length;
const offsets = objects.map((object, i) => {
  const whole = Buffer.concat([Buffer.from(`${i + 1} 0 obj\n`), object, Buffer.from('\nendobj\n')]);
  chunks.push(whole);
  at += whole.length;
  return at - whole.length;
});
const size = objects.length + 2;
const entries = [[0, 0, 65535], ...offsets.map((offset) => [1, offset, 0]), [1, at, 0]].flatMap(([kind, place, generation]) => [kind, ...be(4, place), ...be(2, generation)]);
const xref = deflateSync(Buffer.from(entries));
chunks.push(Buffer.from(`${size - 1} 0 obj\n<< /Type /XRef /Size ${size} /Root 1 0 R /W [1 4 2] /Filter /FlateDecode /Length ${xref.length} >>\nstream\n`), xref, Buffer.from(`\nendstream\nendobj\nstartxref\n${at}\n%%EOF`));
const pdf = Buffer.concat(chunks);
const out = resolve(dirname(fileURLToPath(import.meta.url)), '../src/renderers/pdf/warmUpFile.ts');
writeFileSync(out, `/** Made by scripts/make-warm-up-pdf.mjs. */\nexport const WARM_UP_FILE =\n  '${pdf.toString('base64')}';\n`);
console.log(`${out}: ${pdf.length} bytes`);
