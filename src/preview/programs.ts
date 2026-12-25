import { Archive } from './archive';
import { Compound } from './compound';
import { inMemory, type FileBytes } from './fileBytes';
import { bitmap, pictureIn, pictureOf, startsWith, viewOf, type Picture } from './picture';
import { inflate, uncompress } from './unpack';

/** Where each program keeps the picture of a file. Gives `null` when there is none. */

const ascii = (text: string) => Array.from(text, (letter) => letter.charCodeAt(0));
const latin1 = new TextDecoder('latin1');
/** A picture that is larger is none. */
const MOST = 32 * 1024 * 1024;

/** NX up to 11, SolidWorks up to 2014, Inventor and Solid Edge. */
const STREAMS: [path: string, read: (data: Uint8Array) => Picture | null][] = [
  // The document properties of Inventor, with a thumbnail among them. Its files are
  // the largest, and have this early in their list; the others need all of the list.
  ['\x05Zrxrt4arFafyu34gYa3l3ohgHg', pictureIn],
  ['PreviewPNG', pictureOf],
  ['images/preview', pictureOf],
  // The document properties of Solid Edge.
  ['\x05C3teagxwOttdbfkuIaamtae3Ie', pictureIn],
  // SolidWorks up to about 2005, after the size.
  ['Preview', (data) => bitmap(data.subarray(4))],
  ['Config-0-PreviewPNG', pictureOf],
];

export async function fromCompound(file: FileBytes): Promise<Picture | null> {
  const compound = await Compound.open(file);
  for (const [path, read] of STREAMS) {
    const data = await compound?.stream(path);
    const found = data && read(data);
    if (found) return found;
  }
  return null;
}

/** SolidWorks since 2015, Fusion, FreeCAD and eDrawings. */
const MEMBERS = /^(Config-0-)?PreviewPNG$|\/Previews\/small\.png$|^thumbnails\/Thumbnail\.png$|^preview\.(jpg|png)$/i;

export async function fromArchive(file: FileBytes, head: Uint8Array, isInner = false): Promise<Picture | null> {
  const archive = await Archive.open(file, head);
  if (!archive) return null;
  const member = archive.members.find(({ name }) => MEMBERS.test(name));
  if (member) {
    const data = await archive.read(member);
    return data && pictureOf(data);
  }
  // An assembly of Fusion holds a file for each design, and one that names the first.
  const manifest = !isInner && archive.members.find(({ name }) => name === 'Manifest.json');
  const text = manifest && (await archive.read(manifest));
  const root = text && archive.members.find(({ name }) => name.endsWith('.f3d') && latin1.decode(text).includes(`"${name}"`));
  const design = root && (await archive.read(root));
  return design ? fromArchive(inMemory(design), design, true) : null;
}

const NX = ascii('SPLMSSTR');
const NX_LIST = 25;
/** Most lists are much shorter; the picture is one of the first entries. */
const NX_LONGEST_LIST = 4 * 1024 * 1024;

/** NX since 11: a list of streams follows the header. */
async function fromNx(file: FileBytes): Promise<Picture | null> {
  for (let length = 16 * 1024 - NX_LIST; ; length = NX_LONGEST_LIST) {
    const list = await file.read(NX_LIST, length);
    if (!startsWith(list, ascii('HEADER')) || list.length < 10) return null;
    const view = viewOf(list);
    let left = view.getUint32(6, true);
    let at = 10;
    for (; left > 0 && at + 4 <= list.length; left--) {
      const end = at + 4 + view.getUint32(at, true);
      if (end + 16 > list.length) break;
      if (latin1.decode(list.subarray(at + 4, end)) === '/Root/images/preview') {
        const size = Number(view.getBigUint64(end + 8, true));
        return size > MOST ? null : pictureOf(await file.read(Number(view.getBigUint64(end, true)), size));
      }
      at = end + 16;
    }
    if (left === 0 || length === NX_LONGEST_LIST || NX_LIST + length >= file.size) return null;
  }
}

const CATIA = ascii('V5_CFV2\0');
/** The name of the stream, in UTF-16. */
const CATIA_PREVIEW = ascii('CATPreview').flatMap((byte) => [byte, 0]);
const CATIA_ENTRY = 0x54;
const CATIA_PIECE = 20;

/** CATIA V5: the list of streams is at the end. Each stream is cut into pieces. */
async function fromCatia(file: FileBytes, head: Uint8Array): Promise<Picture | null> {
  const [start, length] = [viewOf(head).getUint32(8), viewOf(head).getUint32(12)];
  if (length > MOST) return null;
  const list = await file.read(start, length);
  const view = viewOf(list);
  for (let name = 0; name + CATIA_PREVIEW.length < list.length; name++) {
    if (!startsWith(list, CATIA_PREVIEW, name)) continue;
    // The name ends a few bytes in front of its entry; how many depends on the version.
    const after = name + CATIA_PREVIEW.length;
    for (let entry = after; entry < after + 16 && entry + CATIA_ENTRY + CATIA_PIECE <= list.length; entry++) {
      const size = view.getUint32(entry + 12);
      const count = view.getUint32(entry + 0x50);
      if (!size || size > MOST || !count || entry + CATIA_ENTRY + count * CATIA_PIECE > list.length) continue;
      const pieces: [start: number, size: number][] = [];
      let sum = 0;
      for (let i = 0; i < count; i++) {
        const piece = entry + CATIA_ENTRY + i * CATIA_PIECE;
        if (view.getUint32(piece + 12) !== sum) break;
        pieces.push([view.getUint32(piece), view.getUint32(piece + 4)]);
        sum += pieces[i][1];
      }
      if (sum !== size || pieces.length !== count) continue;
      const data = new Uint8Array(size);
      let at = 0;
      for (const [from, bytes] of pieces) {
        data.set(await file.read(from, bytes), at);
        at += bytes;
      }
      return pictureIn(data);
    }
  }
  return null;
}

const CREO = ascii('#UGC:');
const CREO_HEADER_END = '#-END_OF_UGC_HEADER\n';
const CREO_LIST = '#UGC_TOC ';
/** Lists have some thirty lines of about eighty letters. */
const CREO_LONGEST_LIST = 64 * 1024;

/**
 * Creo and Pro/ENGINEER: lists in plain text say where each section is. Each
 * names the next list, and all places are counted from the end of the header.
 */
async function fromCreo(file: FileBytes, head: Uint8Array): Promise<Picture | null> {
  let text = latin1.decode(head);
  const base = text.indexOf(CREO_HEADER_END) + CREO_HEADER_END.length;
  const place = (name: string) => {
    const words = new RegExp(`\\n${name} ([0-9a-f]+) ([0-9a-f]+)[ #]`).exec(text);
    return words && { start: base + parseInt(words[1], 16), length: parseInt(words[2], 16) };
  };
  let at = text.indexOf(CREO_LIST);
  if (base < CREO_HEADER_END.length || at < 0) return null;
  text = text.slice(at);
  for (;;) {
    const [, rows, width] = /^#UGC_TOC \d+ (\d+) (\d+) /.exec(text) ?? [];
    text = text.slice(0, text.indexOf('\n') + 1 + Number(rows) * Number(width));
    const found = place('THMB_IMG_MAIN');
    if (found) {
      if (found.length > MOST) return null;
      const section = await file.read(found.start, found.length);
      const data = section.subarray(section.indexOf(10) + 1); // after its title
      return pictureOf(uncompress(data) ?? data);
    }
    const next = place('NEXT_TOC_ENTRY');
    if (!next?.length || next.start <= at) return null;
    at = next.start;
    text = latin1.decode(await file.read(at, Math.min(next.length, CREO_LONGEST_LIST)));
  }
}

const RHINO = ascii('3D Geometry File Format');
const RHINO_PROPERTIES = 0x10000014;
const RHINO_PICTURE = 0x20008025;
/** A mark in place of a block: a number follows, but no content. */
const RHINO_SHORT = 0x80000000;
const RHINO_BITMAP_HEADER = 40;

/** Rhino: the picture is among the properties, close to the start. */
async function fromRhino(file: FileBytes, head: Uint8Array): Promise<Picture | null> {
  const isWide = Number(latin1.decode(head.subarray(24, 32))) >= 50;
  const lengthSize = isWide ? 8 : 4;
  const blockAt = async (at: number) => {
    const block = await file.read(at, 12);
    if (block.length < 12) return null;
    const view = viewOf(block);
    const start = at + 4 + lengthSize;
    const kind = view.getUint32(0, true);
    const length = isWide ? Number(view.getBigUint64(4, true)) : view.getUint32(4, true);
    return { kind, start, end: kind >= RHINO_SHORT ? start : start + length };
  };
  let at = 32;
  // A few blocks come before the picture; a damaged file could have any number.
  for (let i = 0; i < 100; i++) {
    const block = await blockAt(at);
    if (!block) return null;
    if (block.kind === RHINO_PICTURE) {
      if (block.end - block.start > MOST) return null;
      const data = await file.read(block.start, block.end - block.start);
      if (data.length < RHINO_BITMAP_HEADER + 9) return null;
      const size = viewOf(data).getUint32(RHINO_BITMAP_HEADER, true);
      const isPacked = data[RHINO_BITMAP_HEADER + 8] === 1;
      let pixels: Uint8Array | null = data.subarray(RHINO_BITMAP_HEADER + 9, RHINO_BITMAP_HEADER + 9 + size);
      if (isPacked) {
        const packed = await blockAt(block.start + RHINO_BITMAP_HEADER + 9);
        if (!packed) return null;
        // Its checksum follows.
        pixels = await inflate(data.subarray(packed.start - block.start, packed.end - block.start - 4), 'deflate');
      }
      if (!pixels) return null;
      const whole = new Uint8Array(RHINO_BITMAP_HEADER + pixels.length);
      whole.set(data.subarray(0, RHINO_BITMAP_HEADER));
      whole.set(pixels, RHINO_BITMAP_HEADER);
      return bitmap(whole);
    }
    at = block.kind === RHINO_PROPERTIES ? block.start : block.end;
  }
  return null;
}

type Read = (file: FileBytes, head: Uint8Array) => Promise<Picture | null>;

/** The other files, by their first bytes. */
export const READERS: [start: number[], read: Read][] = [
  [NX, fromNx],
  [CATIA, fromCatia],
  [CREO, fromCreo],
  [RHINO, fromRhino],
];
