/**
 * Makes the small files that the 3D engines open once before the first real
 * file, so that the browser has compiled them by then:
 *
 *   node scripts/make-warm-ups.mjs [NIST part saved by NX] [NIST part saved by Inventor] [NIST part saved by Creo] [NIST MTC assembly]
 *
 * The NX and JT files are cut from "90591A141 HEX NUT.prt" of the NIST MTC
 * assembly, the Inventor file from "INV_nist_ftc_11_asme1_2021.ipt" and the Creo
 * file from "nist_ftc_11_asme1_rb_cr10030.prt.2" of the NIST test cases, the
 * SolidWorks file from "nist_mtc_crada_assembly_rev-D.SLDASM" of the NIST MTC;
 * all are in the public domain. Without them only the others are
 * made.
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { deflateRawSync, deflateSync, inflateRawSync, inflateSync } from 'node:zlib';
import { gearsGlb } from './sample-gears.mjs';

const models = join(dirname(fileURLToPath(import.meta.url)), '../src/renderers/model');

function write(format, name, bytes) {
  const folder = join(models, format, 'rust/assets');
  mkdirSync(folder, { recursive: true });
  writeFileSync(join(folder, name), bytes);
  console.log(`${format}/rust/assets/${name} ${(bytes.length / 1024).toFixed(1)} KB`);
}

/** The streams of an NX file by path; see `container.rs` of the NX reader. */
function nxStreams(file) {
  const streams = new Map();
  for (let at of [25, Number(file.readBigUInt64LE(17) & 0xffff_ffff_ffffn)]) {
    at += 6; // HEADER or FOOTER
    const count = file.readUInt32LE(at);
    at += 4;
    for (let i = 0; i < count; i++) {
      const end = at + 4 + file.readUInt32LE(at);
      const [start, length] = [file.readBigUInt64LE(end), file.readBigUInt64LE(end + 8)].map(Number);
      const path = file.toString('latin1', at + 4, end);
      if (start + length <= file.length) streams.set(path, file.subarray(start, start + length));
      at = end + 16;
    }
  }
  return streams;
}

function nxFile(streams) {
  const list = (title, places) => {
    const count = Buffer.alloc(4);
    count.writeUInt32LE(places.length);
    const rows = places.map(([path, start, length]) => {
      const row = Buffer.alloc(4 + path.length + 16);
      row.writeUInt32LE(path.length, 0);
      row.write(path, 4, 'latin1');
      row.writeBigUInt64LE(BigInt(start), 4 + path.length);
      row.writeBigUInt64LE(BigInt(length), 12 + path.length);
      return row;
    });
    return Buffer.concat([Buffer.from(title), count, ...rows]);
  };
  const sizes = [...streams].map(([path, data]) => [path, 0, data.length]);
  let at = 25 + list('HEADER', sizes).length;
  for (const row of sizes) at = (row[1] = at) + row[2];
  const head = Buffer.alloc(25);
  head.write('SPLMSSTR', 0, 'latin1');
  head.writeBigUInt64LE(BigInt(at), 17);
  return Buffer.concat([head, list('HEADER', sizes), ...streams.values(), list('FOOTER', [])]);
}

/** The streams of a compound file (OLE2) by name. */
function compoundStreams(file) {
  const sector = 1 << file.readUInt16LE(30);
  const at = (index) => (index + 1) * sector;
  const tables = [];
  for (let i = 0; i < file.readUInt32LE(44); i++) tables.push(file.subarray(at(file.readUInt32LE(76 + 4 * i)), at(file.readUInt32LE(76 + 4 * i)) + sector));
  const next = Buffer.concat(tables);
  const chain = (start, step, follow, data) => {
    const parts = [];
    for (let i = start; i < 0xfffffffa; i = follow.readUInt32LE(4 * i)) parts.push(data(i, step));
    return Buffer.concat(parts);
  };
  const read = (start) => chain(start, sector, next, (i) => file.subarray(at(i), at(i) + sector));
  const directory = read(file.readUInt32LE(48));
  const small = read(directory.readUInt32LE(116));
  const nextSmall = read(file.readUInt32LE(60));
  const streams = new Map();
  for (let entry = 0; entry < directory.length; entry += 128) {
    if (directory[entry + 66] !== 2) continue;
    const name = directory.toString('utf16le', entry, entry + directory.readUInt16LE(entry + 64) - 2);
    const [start, size] = [directory.readUInt32LE(entry + 116), directory.readUInt32LE(entry + 120)];
    const data = size < 4096 ? chain(start, 64, nextSmall, (i) => small.subarray(64 * i, 64 * i + 64)) : read(start);
    streams.set(name, data.subarray(0, size));
  }
  return streams;
}

/** A compound file. Short streams get zeros at the end, which harms none here. */
function compoundFile(streams) {
  const size = 512;
  const sectors = [];
  const next = [];
  const add = (data) => {
    const start = next.length;
    for (let i = 0; i < data.length; i += size) {
      sectors.push(Buffer.concat([data.subarray(i, i + size)], size));
      next.push(next.length + 1);
    }
    next[next.length - 1] = 0xfffffffe;
    return start;
  };
  const entry = (name, kind, [right, child], start = 0, length = 0) => {
    const entry = Buffer.alloc(128);
    entry.write(name, 0, 'utf16le');
    entry.writeUInt16LE(2 * name.length + 2, 64);
    entry.set([kind, 1], 66);
    [0xffffffff, right, child].forEach((value, i) => entry.writeUInt32LE(value, 68 + 4 * i));
    entry.writeUInt32LE(start, 116);
    entry.writeUInt32LE(length, 120);
    return entry;
  };
  const none = 0xffffffff;
  const [document, ...segment] = [...streams].map(([name, data]) => {
    const whole = Buffer.concat([data], Math.max(data.length, 4096));
    return [name, add(whole), whole.length];
  });
  const directory = [
    entry('Root Entry', 5, [none, 1], 0xfffffffe),
    entry('RSeStorage', 1, [2, 3]),
    entry(document[0], 2, [none, none], document[1], document[2]),
    ...segment.map(([name, start, length], i) => entry(name, 2, [i + 1 < segment.length ? i + 4 : none, none], start, length)),
  ];
  const start = add(Buffer.concat(directory));
  const tables = Math.ceil((next.length * 4) / (size - 4));
  const table = Buffer.alloc(tables * size, 0xff);
  next.forEach((value, i) => table.writeUInt32LE(value, 4 * i));
  for (let i = 0; i < tables; i++) table.writeUInt32LE(0xfffffffd, 4 * (next.length + i));
  const head = Buffer.alloc(size, 0xff);
  Buffer.from('d0cf11e0a1b11ae1', 'hex').copy(head);
  head.fill(0, 8, 76);
  head.set([0x3e, 0, 3, 0, 0xfe, 0xff, 9, 0, 6, 0], 24);
  [tables, start, 0, 4096, 0xfffffffe, 0, 0xfffffffe, 0].forEach((value, i) => head.writeUInt32LE(value, 44 + 4 * i));
  for (let i = 0; i < tables; i++) head.writeUInt32LE(next.length + i, 76 + 4 * i);
  return Buffer.concat([head, ...sectors, table]);
}

/**
 * The graphics of an Inventor part with nothing but its faces, their first
 * mesh, edges and colours; see `segment.rs` of the Inventor reader.
 */
function inventorWarmUp(file) {
  const streams = compoundStreams(file);
  const name = [...streams.keys()].find((name) => name[0] === 'M' && streams.get(name).includes(Buffer.from('PmGraphics', 'utf16le')));
  const [about, packed] = [streams.get(name), streams.get(`B${name.slice(1)}`)];
  const start = about.indexOf(0x78);
  let head = about.length;
  let tables;
  for (let at = start; !tables; at = about.indexOf(0x78, at + 1)) {
    try {
      [tables, head] = [inflateSync(about.subarray(at)), at];
    } catch {
      // That was not the start of the compressed part.
    }
  }
  const data = inflateSync(packed.subarray(18));
  const blocks = tables.readUInt32LE(14);
  const kindsAt = [4, 10, 28].reduce((at, size) => at + 8 + size * tables.readUInt32LE(at), 14) + 4;
  const wanted = ['cfac9ea7', 'a3e99451', 'f3d39ad7', 'cdd86662', '0786eb48', '0886eb48', '0f5648af', 'a6f62bb3'];
  const kept = [];
  let at = 0;
  for (let i = 0; i < blocks; i++) {
    const block = tables.readUInt32LE(18 + 4 * i);
    if (block < 0x80000000) continue;
    const end = at + 8 + (block & 0x7fffffff) + 1;
    if (data[end - 1] !== 0) throw new Error('a record with properties');
    const kind = (data[at + 1] - 1) * 256 + data[at];
    if (wanted.includes(tables.toString('hex', kindsAt + 28 * kind, kindsAt + 28 * kind + 4))) kept.push(data.subarray(at, end));
    else tables.writeUInt32LE(0, 18 + 4 * i);
    at = end;
  }
  const pack = (data) => deflateSync(data, { level: 9 });
  return compoundFile(
    new Map([
      ['UFRxDoc', streams.get('UFRxDoc')],
      [name, Buffer.concat([about.subarray(0, head), pack(tables)])],
      [`B${name.slice(1)}`, Buffer.concat([packed.subarray(0, 18), pack(Buffer.concat(kept))])],
    ]),
  );
}

/** Packs like the Unix program `compress`, as Creo does. */
function lzw(data) {
  const out = [0x1f, 0x9d, 0x90];
  let [held, bits, width, inGroup] = [0, 0, 9, 0];
  const put = (code) => {
    held |= code << bits;
    for (bits += width; bits >= 8; bits -= 8, held >>>= 8) out.push(held & 255);
    inGroup = (inGroup + 1) % 8;
  };
  const known = new Map();
  let code = data[0];
  for (const byte of data.subarray(1)) {
    const longer = known.get(code * 256 + byte);
    if (longer !== undefined) {
      code = longer;
      continue;
    }
    put(code);
    const free = 257 + known.size;
    if (free < 1 << 16) known.set(code * 256 + byte, free);
    if (free === 1 << width && width < 16) {
      while (inGroup) put(0);
      width++;
    }
    code = byte;
  }
  put(code);
  if (bits) out.push(held & 255);
  return Buffer.from(out);
}

/** A Creo part with nothing but its shape, colours and units; see `container.rs` of the Creo reader. */
function creoWarmUp(file) {
  const table = file.indexOf('#UGC_TOC');
  const sections = ['VisibGeom', 'NeuPrtSld', 'BasicText'].map((name) => {
    const start = file.indexOf(`\n#${name}\n`, table) + 1;
    const row = file.toString('latin1', table).match(new RegExp(`\\n${name} \\w+ (\\w+)`));
    const data = file.subarray(start + name.length + 2, start + parseInt(row[1], 16));
    const packed = lzw(data);
    return { name, full: data.length, body: Buffer.concat([Buffer.from(`#${name}\n`), packed]) };
  });
  const width = 81;
  const line = (text) => `${text.padEnd(width - 1, '#')}\n`;
  const head = '#UGC:2 PART\n#-END_OF_UGC_HEADER\n';
  const size = line('').length * (sections.length + 1);
  let at = head.length + size;
  const rows = sections.map(({ name, full, body }) => {
    const row = line(`${name} ${at.toString(16)} ${body.length.toString(16)} ${full.toString(16)} `);
    at += body.length;
    return row;
  });
  return Buffer.concat([Buffer.from(head + line(`#UGC_TOC 2 ${rows.length} ${width} 17`) + rows.join('')), ...sections.map(({ body }) => body)]);
}
/** The streams of a SolidWorks file by path; see `container.rs` of its reader. */
function solidworksStreams(file) {
  const isEnd = (at) =>
    file.readUInt32LE(at + 4) === 0 && file.readUInt16LE(at + 8) > 0 && file.readUInt32LE(at + 12) + file.readUInt32LE(at + 16) + 8 === at;
  let end = file.length - 22;
  while (!isEnd(end)) end--;
  const streams = new Map();
  let at = file.readUInt32LE(end + 16) + 8;
  for (let i = 0; i < file.readUInt16LE(end + 8); i++) {
    const [name, extra, comment] = [28, 30, 32].map((offset) => file.readUInt16LE(at + offset));
    const path = Buffer.from(file.subarray(at + 46, at + 46 + name).map((byte) => (byte << 4) | (byte >> 4))).toString();
    const local = file.readUInt32LE(at + 42) + 8;
    const start = local + 30 + file.readUInt16LE(local + 26) + file.readUInt16LE(local + 28);
    const packed = file.subarray(start, start + file.readUInt32LE(at + 20));
    streams.set(path, file.readUInt16LE(at + 10) === 8 ? inflateRawSync(packed) : packed);
    at += 46 + name + extra + comment;
  }
  return streams;
}

function solidworksFile(streams) {
  const parts = [];
  const list = [];
  let at = 0;
  for (const [path, data] of streams) {
    const name = Buffer.from(Buffer.from(path).map((byte) => (byte << 4) | (byte >> 4)));
    const packed = deflateRawSync(data, { level: 9 });
    const entry = Buffer.alloc(46);
    entry.writeUInt16LE(8, 10);
    entry.writeUInt32LE(packed.length, 20);
    entry.writeUInt32LE(data.length, 24);
    entry.writeUInt16LE(name.length, 28);
    entry.writeUInt32LE(at, 42);
    list.push(entry, name);
    const local = Buffer.alloc(30);
    local.writeUInt16LE(name.length, 26);
    parts.push(local, name, packed);
    at += 30 + name.length + packed.length;
  }
  const entries = Buffer.concat(list);
  const end = Buffer.alloc(22);
  end.writeUInt16LE(streams.size, 8);
  end.writeUInt16LE(streams.size, 10);
  end.writeUInt32LE(entries.length, 12);
  end.writeUInt32LE(at, 16);
  return Buffer.concat([Buffer.alloc(8), ...parts, entries, end]);
}

/** The box of the assembly with 20 of its faces, and the window. */
function solidworksWarmUp(file) {
  const streams = solidworksStreams(file);
  const data = streams.get('Contents/DisplayLists');
  // Where a use starts with its name, which its tag comes before.
  const use = (name, after = 0) => data.lastIndexOf(Buffer.from([0xff, 0xfe, 0xff]), data.indexOf(Buffer.from(name, 'utf16le'), after));
  const box = use('box_rev-D-1@');
  const screw = use('SCREW-1@', box);
  const window = use('window-1@', screw);
  const next = use('SCREW-1@', window);
  const faces = [];
  const first = Buffer.from([4, 0, 0, 0, 8, 0, 0, 0, 2, 0, 0, 0]);
  for (let at = box; (at = data.indexOf(first, at)) >= 0 && at < screw; ) {
    const strips = data.readUInt32LE(at + 12);
    const start = [8, 40].map((before) => at - before).find((start) => data.readUInt32LE(start + 4) === strips);
    let end = at;
    for (let i = 0; i < 6 && start; i++) end += 16 + data.readUInt32LE(end) * data.readUInt32LE(end + 12);
    if (start) faces.push(start - 2);
    at = start ? end : at + 1;
  }
  const kept = 20;
  const start = Buffer.from(data.subarray(box - 2, faces[kept - 1]));
  // The count comes before the class of the first face.
  start.writeUInt16LE(kept, faces[0] - (box - 2) - 26);
  const display = Buffer.concat([start, data.subarray(faces.at(-1), screw - 2), data.subarray(window - 2, next - 2)]);
  const wanted = [...streams].filter(([path]) => path.startsWith('_DL_VERSION_') || path === 'swXmlContents/COMPINSTANCETREE');
  return solidworksFile(new Map([...wanted, ['_MO_VERSION_9000/History', Buffer.alloc(0)], ['Contents/DisplayLists', display]]));
}

write('gltf', 'warm-up.glb', gearsGlb([10, 6]));

const [, , part, inventorPart, creoPart, solidworksAssembly] = process.argv;
if (part) {
  const all = nxStreams(readFileSync(part));
  const wanted = ['FastLoad/RMFastLoad', 'FastLoad/JT', 'UG_PART/ExternalReferences'];
  write('nx', 'warm-up.prt', nxFile(new Map(wanted.map((path) => [`/Root/${path}`, all.get(`/Root/${path}`)]))));
  const meshes = all.get('/Root/FastLoad/JT');
  write('jt', 'warm-up.jt', meshes.subarray(meshes.indexOf('Version ')));
}
if (inventorPart) write('inventor', 'warm-up.ipt', inventorWarmUp(readFileSync(inventorPart)));
if (creoPart) write('creo', 'warm-up.prt', creoWarmUp(readFileSync(creoPart)));
if (solidworksAssembly) write('solidworks', 'warm-up.sldasm', solidworksWarmUp(readFileSync(solidworksAssembly)));
