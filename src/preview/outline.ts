import { outlineModel } from '../renderers/model/shared/modelClient';
import type { FileBytes } from './fileBytes';
import { startsWith, viewOf } from './picture';

/**
 * JT files list their parts at the start, and hold most shapes several times,
 * from fine to coarse. The coarse ones of a file of 200 MB have about 5 MB,
 * and are enough for a picture.
 */

const HEADER_TEXT = 80;
const GUID = 16;
const NUMBER = 8;
/** Pieces of the file closer to one another than this are read together. */
const CLOSE = 64 * 1024;
const MOST_REQUESTS = 24;

/** A small JT file with what a picture of a large one needs, or `null` if that is more than `most` bytes. */
export async function outlineOf(file: FileBytes, head: Uint8Array, most: number, signal: AbortSignal): Promise<ArrayBuffer | null> {
  const version = /^Version (\d+)\.\d+ JT/.exec(String.fromCharCode(...head.subarray(0, HEADER_TEXT)))?.[1];
  if (!version || head.length < 128 || head[HEADER_TEXT] !== 0) return null;
  // Places have eight bytes since JT 10, and four before.
  const wide = Number(version) >= 10;
  const place = wide ? 8 : 4;
  const placeAt = (view: DataView, at: number) => (wide ? Number(view.getBigUint64(at, true)) : view.getUint32(at, true));
  const header = head.slice(0, HEADER_TEXT + 5 + place + GUID);
  const contentsAt = placeAt(viewOf(head), HEADER_TEXT + 5);
  const root = header.subarray(-GUID);

  const count = await file.read(contentsAt, 4);
  if (count.length < 4) return null;
  const entry = GUID + place + 8;
  const listed = viewOf(count).getUint32(0, true) * entry;
  if (listed > most || contentsAt + listed > file.size) return null;
  const contents = (await file.read(contentsAt, 4 + listed)).slice();
  let at = 4;
  while (at < contents.length && !startsWith(contents, root, at)) at += entry;
  if (at + entry > contents.length) return null;
  const view = viewOf(contents);
  const graph = { start: placeAt(view, at + GUID), length: view.getUint32(at + GUID + place, true) };
  if (listed + graph.length > most) return null;

  // The engine gets these three one after the other.
  const put = (view: DataView, at: number, value: number) => (wide ? view.setBigUint64(at, BigInt(value), true) : view.setUint32(at, value, true));
  put(viewOf(header), HEADER_TEXT + 5, header.length);
  put(view, at + GUID, header.length + contents.length);
  const start = new Uint8Array(header.length + contents.length + graph.length);
  start.set(header);
  start.set(contents, header.length);
  start.set(await file.read(graph.start, graph.length), header.length + contents.length);

  const outline = await outlineModel('jt', start.buffer, most - listed - graph.length, signal);
  if (outline.length === 0) return null;
  const numbers = viewOf(outline);
  const segments = Array.from({ length: numbers.getFloat64(0, true) }, (_, i) => ({
    start: numbers.getFloat64(NUMBER * (1 + 2 * i), true),
    length: numbers.getFloat64(NUMBER * (2 + 2 * i), true),
  }));
  const own = outline.subarray(NUMBER * (1 + 2 * segments.length));
  const ranges = together(segments);
  if (ranges.reduce((sum, { start, end }) => sum + end - start, 0) > 2 * most) return null;

  const small = new Uint8Array(own.length + segments.reduce((sum, { length }) => sum + length, 0));
  small.set(own);
  const read = await Promise.all(ranges.map(({ start, end }) => file.read(start, end - start)));
  let [to, range] = [own.length, 0];
  for (const { start, length } of segments) {
    while (ranges[range].end < start + length) range++;
    const from = start - ranges[range].start;
    small.set(read[range].subarray(from, from + length), to);
    to += length;
  }
  return small.buffer;
}

/** The ranges that hold all segments, which are in the order of the file. */
function together(segments: { start: number; length: number }[]): { start: number; end: number }[] {
  for (let close = CLOSE; ; close *= 2) {
    const ranges: { start: number; end: number }[] = [];
    for (const { start, length } of segments) {
      const last = ranges.at(-1);
      if (last && start - last.end <= close) last.end = Math.max(last.end, start + length);
      else ranges.push({ start, end: start + length });
    }
    if (ranges.length <= MOST_REQUESTS) return ranges;
  }
}
