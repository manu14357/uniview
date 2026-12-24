import type { Part, Source } from '../largeFile';

/** Files that start with a list of what is in them, or with the place of that list. */

const viewOf = (data: Uint8Array) => new DataView(data.buffer, data.byteOffset, data.byteLength);
const latin1 = new TextDecoder('latin1');
const latin1Bytes = (text: string) => Uint8Array.from(text, (letter) => letter.charCodeAt(0));

const NX_HEADER = 25;
const NX_FOOTER = 17;
const NX_LONGEST_LIST = 16 * 1024 * 1024;

interface Stream {
  name: Uint8Array;
  start: number;
  end: number;
}

/** NX since 11: one list after the header, and one at the end for what a part does not need. */
export async function nxParts(file: Source, head: Uint8Array, needs: RegExp): Promise<Part[]> {
  const streams: Stream[] = [];
  const readList = async (at: number, title: string) => {
    if (!(at < file.size)) return;
    const list = await file.read([[at, Math.min(at + NX_LONGEST_LIST, file.size)]]);
    if (latin1.decode(list.subarray(0, title.length)) !== title) return;
    const view = viewOf(list);
    let entry = title.length + 4;
    for (let left = view.getUint32(title.length, true); left > 0; left--) {
      const end = entry + 4 + view.getUint32(entry, true);
      const [start, length] = [Number(view.getBigUint64(end, true)), Number(view.getBigUint64(end + 8, true))];
      const name = list.slice(entry + 4, end);
      entry = end + 16;
      // The numbers of folders mean something else.
      if (length > 0 && start + length <= file.size && needs.test(latin1.decode(name))) streams.push({ name, start, end: start + length });
    }
  };
  await readList(NX_HEADER, 'HEADER');
  await readList(Number(viewOf(head).getBigUint64(NX_FOOTER, true) & 0xffffffffffffn), 'FOOTER');

  const list = new Uint8Array(streams.reduce((sum, { name }) => sum + 20 + name.length, NX_HEADER + 10));
  list.set(head.subarray(0, NX_FOOTER));
  list.set(latin1Bytes('HEADER'), NX_HEADER);
  const view = viewOf(list);
  view.setUint32(NX_HEADER + 6, streams.length, true);
  let entry = NX_HEADER + 10;
  let at = list.length;
  for (const { name, start, end } of streams) {
    view.setUint32(entry, name.length, true);
    list.set(name, entry + 4);
    entry += 20 + name.length;
    view.setBigUint64(entry - 16, BigInt(at), true);
    view.setBigUint64(entry - 8, BigInt(end - start), true);
    at += end - start;
  }
  return [list, ...streams.map(({ start, end }): Part => [start, end])];
}

const JT_CONTENTS = 85;
const JT_GUID = 16;
const JT_MOST = 2_000_000;
/** The scene graph, and the triangles of the shapes in all levels of detail. The others are exact shapes, notes and properties. */
const isShown = (kind: number) => kind === 1 || (kind >= 6 && kind <= 16);

/** JT: the header has the place of the table of contents. */
export async function jtParts(file: Source, head: Uint8Array): Promise<Part[] | null> {
  const version = Number(/^Version (\d+)/.exec(latin1.decode(head.subarray(0, 80)))?.[1]);
  if (!(version >= 8) || head[80] !== 0) return null;
  const wide = version >= 10 ? 8 : 4;
  const placeAt = (view: DataView, at: number) => (wide === 8 ? Number(view.getBigUint64(at, true)) : view.getUint32(at, true));
  const contents = placeAt(viewOf(head), JT_CONTENTS);
  const count = viewOf(await file.read([[contents, contents + 4]])).getUint32(0, true);
  const size = JT_GUID + wide + 8;
  if (count > JT_MOST) return null;
  const table = await file.read([[contents + 4, contents + 4 + count * size]]);
  const view = viewOf(table);
  const entries: { at: number; place: number; length: number }[] = [];
  for (let at = 0; at < table.length; at += size) {
    const [place, length] = [placeAt(view, at + JT_GUID), view.getUint32(at + JT_GUID + wide, true)];
    if (isShown(view.getUint32(at + size - 4, true) >>> 24) && place + length <= file.size) entries.push({ at, place, length });
  }

  entries.sort((a, b) => a.place - b.place); // neighbours are read together
  const start = JT_CONTENTS + wide + JT_GUID;
  const list = new Uint8Array(start + 4 + entries.length * size);
  const out = viewOf(list);
  const setPlace = (at: number, place: number) => (wide === 8 ? out.setBigUint64(at, BigInt(place), true) : out.setUint32(at, place, true));
  list.set(head.subarray(0, start));
  setPlace(JT_CONTENTS, start);
  out.setUint32(start, entries.length, true);
  let place = list.length;
  entries.forEach(({ at, length }, i) => {
    const entry = start + 4 + i * size;
    list.set(table.subarray(at, at + size), entry);
    setPlace(entry + JT_GUID, place);
    place += length;
  });
  if (wide === 4 && place > 0xffffffff) return null;
  return [list, ...entries.map(({ place, length }): Part => [place, place + length])];
}
