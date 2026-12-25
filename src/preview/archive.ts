import type { FileBytes } from './fileBytes';
import { startsWith, viewOf } from './picture';
import { inflate, MOST_UNPACKED } from './unpack';
import { unzstd } from './zstd';

/**
 * ZIP files, and the files of SolidWorks since 2015. Those are laid out in
 * the same way, but with other signatures, a header of their own, and names
 * whose bytes are turned.
 */

const LOCAL_ENTRY = 30;
const CENTRAL_ENTRY = 46;
const END_ENTRY = 22;
/** After the list there can be a comment, or data of SolidWorks. Most files have little there. */
const LONGEST_ENDS = [32 * 1024, 65536 + END_ENTRY];
/** In front of the end, archives of more than 4 GB or 65,535 files say where they have these numbers with 64 bits (ZIP64). */
const WIDE_PLACE = 20;
const WIDE_END = 56;
/** In place of a number that needs 64 bits. */
const TOO_WIDE = 0xffffffff;
const WIDE_NUMBERS = 1;
const STORED = 0;
const DEFLATE = 8;
const ZSTANDARD = 93;
/** What a local entry can have more than the one in the list. */
const SPARE = 256;

const SOLIDWORKS_HEADER = 8;
const SOLIDWORKS_MARK = [0x14, 0x00, 0x06, 0x00, 0x08, 0x00];

export const isZip = (head: Uint8Array) => startsWith(head, [0x50, 0x4b, 0x03, 0x04]);

/** A few bytes that mean nothing come between the header and the signature of the first entry. */
const SOLIDWORKS_LAST_MARK = 32;

export function isSolidWorks(head: Uint8Array): boolean {
  for (let at = SOLIDWORKS_HEADER; at <= SOLIDWORKS_LAST_MARK; at++) if (startsWith(head, SOLIDWORKS_MARK, at)) return true;
  return false;
}

interface Member {
  name: string;
  method: number;
  packed: number;
  size: number;
  local: number;
}

export class Archive {
  private constructor(
    private readonly file: FileBytes,
    readonly members: Member[],
  ) {}

  static async open(file: FileBytes, head: Uint8Array): Promise<Archive | null> {
    const isOwn = isSolidWorks(head);
    const base = isOwn ? SOLIDWORKS_HEADER : 0;
    const turn = isOwn ? head[7] & 7 : 0;
    for (const longest of LONGEST_ENDS) {
      const tailStart = Math.max(file.size - longest, 0);
      const tail = await file.read(tailStart, longest);
      const view = viewOf(tail);
      // The signature differs from file to file, so the end is found by its numbers.
      for (let at = tail.length - END_ENTRY; at >= 0; at--) {
        let count = view.getUint16(at + 10, true);
        if (view.getUint32(at + 4, true) !== 0 || count === 0 || view.getUint16(at + 8, true) !== count) continue;
        let size = view.getUint32(at + 12, true);
        let start = view.getUint32(at + 16, true) + base;
        if (start + size !== tailStart + at) {
          const wide = isOwn || at < WIDE_PLACE ? null : await wideEnd(file, tail.subarray(at - WIDE_PLACE, at));
          if (!wide) continue;
          [count, size, start] = wide;
        }
        return new Archive(file, readList(await file.read(start, size), count, base, turn));
      }
    }
    return null;
  }

  async read({ name, local, method, packed, size }: Member): Promise<Uint8Array | null> {
    if (packed > MOST_UNPACKED || size > MOST_UNPACKED) return null;
    const entry = await this.file.read(local, LOCAL_ENTRY + name.length + SPARE + packed);
    if (entry.length < LOCAL_ENTRY) return null;
    const view = viewOf(entry);
    const start = LOCAL_ENTRY + view.getUint16(26, true) + view.getUint16(28, true);
    const isAll = start + packed <= entry.length;
    const data = isAll ? entry.subarray(start, start + packed) : await this.file.read(local + start, packed);
    if (method === DEFLATE) return inflate(data, 'deflate-raw');
    if (method === ZSTANDARD) return unzstd(data, size);
    return method === STORED ? data : null;
  }
}

/** The count, size and place of the list, from where `place` says. */
async function wideEnd(file: FileBytes, place: Uint8Array): Promise<[count: number, size: number, start: number] | null> {
  if (!startsWith(place, [0x50, 0x4b, 6, 7])) return null;
  const at = Number(viewOf(place).getBigUint64(8, true));
  const end = await file.read(at, WIDE_END);
  if (end.length < WIDE_END || !startsWith(end, [0x50, 0x4b, 6, 6])) return null;
  const [count, size, start] = [32, 40, 48].map((offset) => Number(viewOf(end).getBigUint64(offset, true)));
  return start + size <= at ? [count, size, start] : null;
}

function readList(list: Uint8Array, count: number, base: number, turn: number): Member[] {
  const members: Member[] = [];
  const view = viewOf(list);
  const text = new TextDecoder();
  for (let at = 0; members.length < count && at + CENTRAL_ENTRY <= list.length; ) {
    const length = view.getUint16(at + 28, true);
    const start = at + CENTRAL_ENTRY;
    const name = list.subarray(start, start + length).map((byte) => (byte << turn) | (byte >> (8 - turn)));
    const next = start + length + view.getUint16(at + 30, true);
    const numbers = [24, 20, 42].map((offset) => view.getUint32(at + offset, true));
    if (numbers.includes(TOO_WIDE)) widen(numbers, list.subarray(start + length, next));
    const [size, packed, local] = numbers;
    members.push({ name: text.decode(name), method: view.getUint16(at + 10, true), packed, size, local: local + base });
    at = next + view.getUint16(at + 32, true);
  }
  return members;
}

/** Puts the numbers that need 64 bits in place; `extra` has them in this order. */
function widen(numbers: number[], extra: Uint8Array) {
  const view = viewOf(extra);
  for (let at = 0; at + 4 <= extra.length; at += 4 + view.getUint16(at + 2, true)) {
    if (view.getUint16(at, true) !== WIDE_NUMBERS) continue;
    let place = at + 4;
    numbers.forEach((number, i) => {
      if (number !== TOO_WIDE || place + 8 > extra.length) return;
      numbers[i] = Number(view.getBigUint64(place, true));
      place += 8;
    });
    return;
  }
}
