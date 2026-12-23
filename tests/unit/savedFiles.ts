import { deflateRawSync } from 'node:zlib';

/** Small files built like those of CAD programs, with a picture inside. */

const ascii = (text: string) => Buffer.from(text, 'latin1');

/** The start of a PNG of this size: enough to be told as one. */
export function png(width: number, height: number): Buffer {
  const data = Buffer.alloc(64);
  Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13]).copy(data);
  ascii('IHDR').copy(data, 12);
  data.writeUInt32BE(width, 16);
  data.writeUInt32BE(height, 20);
  data[24] = 8;
  data[25] = 2;
  return data;
}

/** The start of a JPEG of this size. */
export function jpeg(width: number, height: number): Buffer {
  const data = Buffer.alloc(64);
  Buffer.from([0xff, 0xd8, 0xff, 0xe0, 0, 16]).copy(data);
  ascii('JFIF\0').copy(data, 6);
  Buffer.from([0xff, 0xc0, 0, 17, 8]).copy(data, 20);
  data.writeUInt16BE(height, 25);
  data.writeUInt16BE(width, 27);
  data[29] = 3;
  data[62] = 0xff;
  data[63] = 0xd9;
  return data;
}

export interface Entry {
  name: string;
  data: Uint8Array;
}

interface Kind {
  before: Buffer;
  /** Added to all places. */
  base: number;
  signatures: [local: number[], central: number[], end: number[]];
  /** The bytes of names are turned by so many bits. */
  turn: number;
}

/** `pad` bytes in front of the list of entries make the file larger. */
function container(entries: Entry[], { before, base, signatures, turn }: Kind, pad: number): Buffer {
  const [local, central, end] = signatures.map((s) => Buffer.from(s));
  const parts = [before];
  const list: Buffer[] = [];
  let at = before.length;
  for (const { name, data } of entries) {
    const packed = deflateRawSync(data);
    const letters = Buffer.from([...ascii(name)].map((byte) => ((byte >> turn) | (byte << (8 - turn))) & 0xff));
    const fields = Buffer.alloc(26);
    fields.set([20, 0, 6, 0, 8, 0]);
    fields.writeUInt32LE(packed.length, 14);
    fields.writeUInt32LE(data.length, 18);
    fields.writeUInt16LE(letters.length, 22);
    const place = Buffer.alloc(14);
    place.writeUInt32LE(at - base, 10);
    list.push(central, Buffer.from([20, 0]), fields, place, letters);
    parts.push(local, fields, letters, packed);
    at += 30 + letters.length + packed.length;
  }
  const directory = Buffer.concat(list);
  const last = Buffer.alloc(18);
  last.writeUInt16LE(entries.length, 4);
  last.writeUInt16LE(entries.length, 6);
  last.writeUInt32LE(directory.length, 8);
  last.writeUInt32LE(at + pad - base, 12);
  return Buffer.concat([...parts, Buffer.alloc(pad), directory, end, last]);
}

const PK: Kind['signatures'] = [[0x50, 0x4b, 3, 4], [0x50, 0x4b, 1, 2], [0x50, 0x4b, 5, 6]];

export const zip = (entries: Entry[], pad = 0) => container(entries, { before: Buffer.alloc(0), base: 0, signatures: PK, turn: 0 }, pad);

/** SolidWorks since 2015: the last byte of its header says how names are turned. */
export const solidWorks = (entries: Entry[], pad = 0) =>
  container(entries, { before: Buffer.from([1, 2, 3, 4, 0, 0, 4, 0x2b, 9]), base: 8, signatures: [[7, 7, 7, 7], [8, 8, 8, 8], [9, 9, 9, 9]], turn: 3 }, pad);

/** NX since 11. */
export function nx(entries: Entry[]): Buffer {
  const size = entries.reduce((sum, { name }) => sum + 20 + name.length, 35);
  const head = Buffer.alloc(size);
  ascii('SPLMSSTR').copy(head);
  ascii('HEADER').copy(head, 25);
  head.writeUInt32LE(entries.length, 31);
  let at = 35;
  let place = size;
  for (const { name, data } of entries) {
    head.writeUInt32LE(name.length, at);
    ascii(name).copy(head, at + 4);
    at += 4 + name.length;
    head.writeBigUInt64LE(BigInt(place), at);
    head.writeBigUInt64LE(BigInt(data.length), at + 8);
    at += 16;
    place += data.length;
  }
  return Buffer.concat([head, ...entries.map(({ data }) => data)]);
}

const SECTOR = 512;
const END = 0xfffffffe;
const FREE = 0xffffffff;

/** A compound file with one stream, in a folder if its name has one. */
export function compound(path: string, content: Uint8Array): Buffer {
  const names = ['Root Entry', ...path.split('/')];
  const isSmall = content.length < 4096;
  const sectorsOf = (length: number) => Math.ceil(length / SECTOR);
  // Sector 0 has the links, 1 the directory, 2 the links of mini sectors; the content follows.
  const count = sectorsOf(content.length);
  const links = Buffer.alloc(SECTOR, 0xff);
  [0xfffffffd, END, END].forEach((link, i) => links.writeUInt32LE(link, i * 4));
  for (let i = 0; i < count; i++) links.writeUInt32LE(i === count - 1 ? END : i + 4, (i + 3) * 4);
  const miniLinks = Buffer.alloc(SECTOR, 0xff);
  const minis = Math.ceil(content.length / 64);
  if (isSmall) for (let i = 0; i < minis; i++) miniLinks.writeUInt32LE(i === minis - 1 ? END : i + 1, i * 4);

  const directory = Buffer.alloc(SECTOR);
  names.forEach((name, i) => {
    const at = i * 128;
    const isLast = i === names.length - 1;
    Buffer.from(name, 'utf16le').copy(directory, at);
    directory.writeUInt16LE((name.length + 1) * 2, at + 64);
    directory[at + 66] = i === 0 ? 5 : isLast ? 2 : 1;
    directory.writeUInt32LE(FREE, at + 68);
    directory.writeUInt32LE(FREE, at + 72);
    directory.writeUInt32LE(isLast ? FREE : i + 1, at + 76);
    const isHere = isSmall ? i === 0 : isLast;
    directory.writeUInt32LE(isHere ? 3 : 0, at + 116);
    directory.writeUInt32LE(isHere || isLast ? content.length : 0, at + 120);
  });

  const head = Buffer.alloc(SECTOR);
  head.set([0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]);
  head.writeUInt16LE(9, 30);
  head.writeUInt16LE(6, 32);
  head.writeUInt32LE(1, 44);
  head.writeUInt32LE(1, 48);
  head.writeUInt32LE(4096, 56);
  head.writeUInt32LE(2, 60);
  head.writeUInt32LE(1, 64);
  head.writeUInt32LE(END, 68);
  head.fill(0xff, 76);
  head.writeUInt32LE(0, 76);
  const body = Buffer.alloc(count * SECTOR);
  body.set(content);
  return Buffer.concat([head, links, directory, miniLinks, body]);
}
