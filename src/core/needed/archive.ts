import { Archive } from '../../preview/archive';
import type { Part, Source } from '../largeFile';

const LOCAL_ENTRY = 30;
const LIST_ENTRY = 46;
const END_ENTRY = 22;
/** More would need the numbers of ZIP64, which the engines do not read. What is needed of a larger archive is small enough. */
const MOST_FILES = 0xfffe;
/** Places in files of SolidWorks count from here on. */
const SOLIDWORKS_HEADER = 8;

/**
 * ZIP files, and those of SolidWorks since 2015. All files in it stay in the
 * list, because a reader may look at their names, but those that nobody needs are empty.
 */
export async function archiveParts(file: Source, head: Uint8Array, needs: RegExp): Promise<Part[] | null> {
  const read = (start: number, length: number) => file.read([[start, Math.min(start + length, file.size)]]);
  const bytes = { size: file.size, read, has: () => true, expect: () => undefined };
  const archive = await Archive.open(bytes, head);
  if (!archive) return null;
  const isZip = head[0] === 0x50 && head[1] === 0x4b;
  const base = isZip ? 0 : SOLIDWORKS_HEADER;
  const turn = isZip ? 0 : head[7] & 7;
  const { members } = archive;
  if (members.length > MOST_FILES || !members.some(({ name }) => needs.test(name))) return null;
  const text = new TextEncoder();
  const names = members.map(({ name }) => text.encode(name).map((byte) => (byte >> turn) | (byte << (8 - turn))));
  // Each file ends where the next one starts. Only of the last one the header tells its length.
  const last = members.reduce((a, b) => (b.local > a.local ? b : a));
  const lastHeader = new DataView((await file.read([[last.local, last.local + LOCAL_ENTRY]])).slice().buffer);
  const end = last.local + LOCAL_ENTRY + lastHeader.getUint16(26, true) + lastHeader.getUint16(28, true) + last.packed;
  const places = [...new Set(members.map(({ local }) => local))].sort((a, b) => a - b);
  const next = new Map(places.map((place, i) => [place, places[i + 1] ?? end]));

  const parts: Part[] = [[0, places[0]]];
  let at = places[0];
  const list = new Uint8Array(names.reduce((sum, name) => sum + LIST_ENTRY + name.length, END_ENTRY));
  const view = new DataView(list.buffer);
  let entry = 0;
  members.forEach(({ name, method, packed, size, local }, i) => {
    if (isZip) list.set([0x50, 0x4b, 1, 2], entry);
    if (needs.test(name)) {
      const end = next.get(local)!;
      if (end < local + packed) throw new RangeError('The files in the archive overlap.');
      view.setUint16(entry + 10, method, true);
      view.setUint32(entry + 20, packed, true);
      view.setUint32(entry + 24, Math.min(size, 0xffffffff), true);
      view.setUint32(entry + 42, at - base, true);
      parts.push([local, end]);
      at += end - local;
    }
    view.setUint16(entry + 28, names[i].length, true);
    list.set(names[i], entry + LIST_ENTRY);
    entry += LIST_ENTRY + names[i].length;
  });
  if (isZip) list.set([0x50, 0x4b, 5, 6], entry);
  view.setUint16(entry + 8, members.length, true);
  view.setUint16(entry + 10, members.length, true);
  view.setUint32(entry + 12, entry, true);
  view.setUint32(entry + 16, at - base, true);
  parts.push(list);
  return parts;
}
