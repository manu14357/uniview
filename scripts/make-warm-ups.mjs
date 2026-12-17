/**
 * Makes the small files that the 3D engines open once before the first real
 * file, so that the browser has compiled them by then:
 *
 *   node scripts/make-warm-ups.mjs [NIST part saved by NX]
 *
 * The NX and JT files are cut from "90591A141 HEX NUT.prt" of the NIST MTC
 * assembly, which is in the public domain. Without it only the others are made.
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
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

write('gltf', 'warm-up.glb', gearsGlb([10, 6]));

const part = process.argv[2];
if (part) {
  const all = nxStreams(readFileSync(part));
  const wanted = ['FastLoad/RMFastLoad', 'FastLoad/JT', 'UG_PART/ExternalReferences'];
  write('nx', 'warm-up.prt', nxFile(new Map(wanted.map((path) => [`/Root/${path}`, all.get(`/Root/${path}`)]))));
  const meshes = all.get('/Root/FastLoad/JT');
  write('jt', 'warm-up.jt', meshes.subarray(meshes.indexOf('Version ')));
}
