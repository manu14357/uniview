import { LargeFile, takeParts } from '../../src/core/largeFile';

/** Makes files huge by something that no viewer needs. Nothing of it is in memory: its bytes are the same few again and again. */

const BLOCK = new Blob([new Uint8Array(16 * 1024 * 1024).fill(0xa5)]);

function filler(size: number): Blob {
  const blocks = Array.from({ length: Math.ceil(size / BLOCK.size) }, () => BLOCK);
  return new Blob(blocks).slice(0, size);
}

const viewOf = (data: Uint8Array) => new DataView(data.buffer, data.byteOffset, data.byteLength);
const bytesOf = (text: string) => Uint8Array.from(text, (letter) => letter.charCodeAt(0));
/** A copy with a length that can be written to. */
const copyOf = (data: Uint8Array, length = data.length) => {
  const copy = new Uint8Array(length);
  copy.set(data.subarray(0, length));
  return copy;
};

/** Adds a file to an archive. Places count from `base` on, and the halves of the bytes of names can be swapped. */
export function withMember(archive: Uint8Array, name: string, size: number, base = 0, isTurned = false): Blob {
  const end = copyOf(archive.subarray(archive.length - 22));
  const listAt = viewOf(end).getUint32(16, true) + base;
  const letters = bytesOf(name).map((byte) => (isTurned ? (byte >> 4) | (byte << 4) : byte));
  const local = new Uint8Array(30 + letters.length);
  local.set(bytesOf('PK\x03\x04'));
  viewOf(local).setUint16(26, letters.length, true);
  local.set(letters, 30);
  const entry = new Uint8Array(46 + letters.length);
  entry.set(bytesOf('PK\x01\x02'));
  viewOf(entry).setUint32(20, size, true);
  viewOf(entry).setUint32(24, size, true);
  viewOf(entry).setUint16(28, letters.length, true);
  viewOf(entry).setUint32(42, listAt - base, true);
  entry.set(letters, 46);
  const list = archive.slice(listAt, archive.length - 22);
  const count = viewOf(end).getUint16(10, true) + 1;
  viewOf(end).setUint16(8, count, true);
  viewOf(end).setUint16(10, count, true);
  viewOf(end).setUint32(12, list.length + entry.length, true);
  viewOf(end).setUint32(16, listAt + local.length + size - base, true);
  return new Blob([archive.slice(0, listAt), local, filler(size), list, entry, end]);
}

/**
 * The same for a ZIP file of more than 4 GB, with the numbers of ZIP64. The other files come after the added one.
 * Not a blob: those of Node.js end at 4 GB.
 */
export function withWideMember(archive: Uint8Array, name: string, size: number, signal: AbortSignal): LargeFile {
  const end = copyOf(archive.subarray(archive.length - 22));
  const listAt = viewOf(end).getUint32(16, true);
  const local = new Uint8Array(30 + name.length);
  local.set(bytesOf('PK\x03\x04'));
  viewOf(local).setUint16(26, name.length, true);
  local.set(bytesOf(name), 30);
  const moved = local.length + size;

  /** An entry of the list with its wide numbers behind the name. */
  const wide = (entry: Uint8Array, letters: Uint8Array, numbers: [field: number, value: number][]) => {
    const extra = new Uint8Array(4 + numbers.length * 8);
    viewOf(extra).setUint16(0, 1, true);
    viewOf(extra).setUint16(2, numbers.length * 8, true);
    numbers.forEach(([field, value], i) => {
      viewOf(entry).setUint32(field, 0xffffffff, true);
      viewOf(extra).setBigUint64(4 + i * 8, BigInt(value), true);
    });
    viewOf(entry).setUint16(28, letters.length, true);
    viewOf(entry).setUint16(30, extra.length, true);
    viewOf(entry).setUint16(32, 0, true);
    return [entry, letters, extra];
  };
  const added = new Uint8Array(46);
  added.set(bytesOf('PK\x01\x02'));
  const list = wide(added, bytesOf(name), [[24, size], [20, size]]);
  for (let at = listAt; at < archive.length - 22; ) {
    const view = viewOf(archive.subarray(at));
    const letters = archive.slice(at + 46, at + 46 + view.getUint16(28, true));
    list.push(...wide(archive.slice(at, at + 46), letters, [[42, view.getUint32(42, true) + moved]]));
    at += 46 + letters.length + view.getUint16(30, true) + view.getUint16(32, true);
  }
  const listSize = list.reduce((sum, part) => sum + part.length, 0);
  const count = viewOf(end).getUint16(10, true) + 1;
  const wideEnd = new Uint8Array(56 + 20);
  wideEnd.set(bytesOf('PK\x06\x06'));
  viewOf(wideEnd).setBigUint64(4, 44n, true);
  [count, count, listSize, listAt + moved].forEach((value, i) => viewOf(wideEnd).setBigUint64(24 + i * 8, BigInt(value), true));
  wideEnd.set(bytesOf('PK\x06\x07'), 56);
  viewOf(wideEnd).setBigUint64(64, BigInt(listAt + moved + listSize), true);
  viewOf(wideEnd).setUint32(72, 1, true);
  end.fill(0xff, 8, 20);
  const rest = Buffer.concat([archive.subarray(0, listAt), ...list, wideEnd, end]);
  const all = moved + rest.length;
  const read = async (from: number, to: number) => {
    const bytes = new Uint8Array(to - from);
    if (from < local.length) bytes.set(local.subarray(from, to));
    if (to > moved) bytes.set(rest.subarray(Math.max(from - moved, 0), to - moved), Math.max(moved - from, 0));
    return bytes;
  };
  const pieces = () => {
    throw new Error('Nobody needs all of it.');
  };
  return new LargeFile(all, copyOf(local).buffer, pieces, undefined, signal, takeParts(read, { close: 512, atOnce: 4, most: Infinity }));
}

/** Adds a stream to an NX file, in the second list. */
export function withNxStream(file: Uint8Array, name: string, size: number): Blob {
  const start = copyOf(file);
  viewOf(start).setBigUint64(17, BigInt(file.length + size), true);
  const list = new Uint8Array(30 + name.length);
  list.set(bytesOf('FOOTER'));
  viewOf(list).setUint32(6, 1, true);
  viewOf(list).setUint32(10, name.length, true);
  list.set(bytesOf(name), 14);
  viewOf(list).setBigUint64(14 + name.length, BigInt(file.length), true);
  viewOf(list).setBigUint64(22 + name.length, BigInt(size), true);
  return new Blob([start, filler(size), list]);
}

/** Adds a segment to a JT file of version 9, whose table of contents moves to the end. */
export function withJtSegment(file: Uint8Array, kind: number, size: number): Blob {
  const start = copyOf(file);
  const contents = viewOf(start).getUint32(85, true);
  const length = 4 + viewOf(start).getUint32(contents, true) * 28;
  const table = copyOf(file.subarray(contents, contents + length), length + 28);
  viewOf(table).setUint32(0, length / 28 + 1, true);
  table.fill(0x77, length, length + 16);
  viewOf(table).setUint32(length + 16, file.length, true);
  viewOf(table).setUint32(length + 20, size, true);
  viewOf(table).setUint32(length + 24, kind << 24, true);
  viewOf(start).setUint32(85, file.length + size, true);
  return new Blob([start, filler(size), table]);
}

/** Puts a picture in front of the geometry of a GLB file. */
export function withPicture(file: Uint8Array, size: number): Blob {
  const length = viewOf(file).getUint32(12, true);
  const json = JSON.parse(new TextDecoder().decode(file.subarray(20, 20 + length)));
  for (const view of json.bufferViews) view.byteOffset = (view.byteOffset ?? 0) + size;
  json.bufferViews.push({ buffer: 0, byteLength: size });
  json.images = [{ bufferView: json.bufferViews.length - 1, mimeType: 'image/png' }];
  json.buffers[0].byteLength += size;
  const text = JSON.stringify(json);
  const description = bytesOf(text.padEnd(Math.ceil(text.length / 4) * 4));
  const head = new Uint8Array(20 + description.length + 8);
  head.set(file.subarray(0, 20));
  head.set(description, 20);
  head.set(file.subarray(20 + length, 28 + length), 20 + description.length);
  const binary = file.slice(28 + length);
  viewOf(head).setUint32(8, head.length + size + binary.length, true);
  viewOf(head).setUint32(12, description.length, true);
  viewOf(head).setUint32(20 + description.length, size + binary.length, true);
  return new Blob([head, filler(size), binary]);
}

const SECTOR = 512;
const NUMBERS = SECTOR / 4;
const END = 0xfffffffe;
const FREE = 0xffffffff;

/** Adds a stream to a compound file with small sectors, whose links then take many of them. */
export function withStream(file: Uint8Array, name: string, size: number): Blob {
  const header = copyOf(file.subarray(0, SECTOR));
  const view = viewOf(header);
  const old = file.length / SECTOR - 1;
  const sectorAt = (sector: number) => file.subarray((sector + 1) * SECTOR, (sector + 2) * SECTOR);
  const links: number[] = [];
  for (let i = 0; links.length < old; i++) {
    const table = viewOf(sectorAt(view.getUint32(76 + i * 4, true)));
    for (let k = 0; k < NUMBERS; k++) links.push(table.getUint32(k * 4, true));
  }
  const folders: Uint8Array[] = [];
  for (let at = view.getUint32(48, true); at < END - 4; at = links[at]) folders.push(sectorAt(at));
  const directory = copyOf(Buffer.concat(folders), (folders.length + 1) * SECTOR);
  const list = viewOf(directory);
  const added = folders.length * SECTOR;
  let last = list.getUint32(76, true) * 128;
  while (list.getUint32(last + 72, true) !== FREE) last = list.getUint32(last + 72, true) * 128;
  list.setUint32(last + 72, added / 128, true);
  directory.set(Buffer.from(name, 'utf16le'), added);
  list.setUint16(added + 64, name.length * 2 + 2, true);
  directory[added + 66] = 2;
  directory.fill(0xff, added + 68, added + 80);

  const [folderAt, streamAt] = [old, old + folders.length + 1];
  const tableAt = streamAt + Math.ceil(size / SECTOR);
  list.setUint32(added + 116, streamAt, true);
  list.setUint32(added + 120, size, true);
  let [tables, more] = [0, 0];
  for (let i = 0; i < 4; i++) {
    tables = Math.ceil((tableAt + tables + more) / NUMBERS);
    more = Math.ceil(Math.max(tables - 109, 0) / (NUMBERS - 1));
  }
  const all = new Uint32Array(tables * NUMBERS).fill(FREE);
  all.set(links.slice(0, old));
  for (let i = folderAt; i < tableAt; i++) all[i] = i === streamAt - 1 || i === tableAt - 1 ? END : i + 1;
  all.fill(0xfffffffd, tableAt, tableAt + tables);
  const lists = new Uint32Array(more * NUMBERS).fill(FREE);
  for (let i = 0; i < tables; i++) {
    if (i < 109) view.setUint32(76 + i * 4, tableAt + i, true);
    else lists[i - 109 + Math.floor((i - 109) / (NUMBERS - 1))] = tableAt + i;
  }
  for (let i = 1; i <= more; i++) lists[i * NUMBERS - 1] = i < more ? tableAt + tables + i : END;
  view.setUint32(44, tables, true);
  view.setUint32(48, folderAt, true);
  view.setUint32(68, more ? tableAt + tables : END, true);
  view.setUint32(72, more, true);
  return new Blob([header, file.slice(SECTOR), directory, filler(Math.ceil(size / SECTOR) * SECTOR), all, lists]);
}
