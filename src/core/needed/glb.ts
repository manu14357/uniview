import type { Part, Source } from '../largeFile';

const HEADER = 12;
const CHUNK = 8;
/** A longer description takes longer to read than its pictures. */
const LONGEST_JSON = 32 * 1024 * 1024;
const JSON_CHUNK = 0x4e4f534a;
const BINARY_CHUNK = 0x004e4942;

interface Stretch {
  buffer?: number;
  byteOffset?: number;
  byteLength: number;
}
interface View extends Stretch {
  extensions?: Record<string, Partial<Stretch> | undefined>;
}
interface Description {
  buffers?: { uri?: string; byteLength: number }[];
  bufferViews?: View[];
  images?: { bufferView?: number }[];
}

const viewOf = (data: Uint8Array) => new DataView(data.buffer, data.byteOffset, data.byteLength);

/** GLB without its pictures, which are not shown and most of many files. */
export async function glbParts(file: Source, head: Uint8Array): Promise<Part[] | null> {
  const view = viewOf(head);
  const length = view.getUint32(HEADER, true);
  if (view.getUint32(4, true) !== 2 || view.getUint32(HEADER + 4, true) !== JSON_CHUNK || length > LONGEST_JSON) return null;
  const jsonAt = HEADER + CHUNK;
  const chunkAt = Math.ceil((jsonAt + length) / 4) * 4;
  const text = new TextDecoder().decode(await file.read([[jsonAt, jsonAt + length]]));
  const json = JSON.parse(text.replace(/\0+$/, '')) as Description;
  const chunk = viewOf(await file.read([[chunkAt, chunkAt + CHUNK]]));
  const [size, start] = [chunk.getUint32(0, true), chunkAt + CHUNK];
  const { buffers, bufferViews, images } = json;
  if (chunk.getUint32(4, true) !== BINARY_CHUNK || start + size > file.size || !buffers?.[0] || buffers[0].uri || !bufferViews) return null;

  const pictures = new Set(images?.map(({ bufferView }) => bufferView));
  const gaps: [from: number, to: number][] = [];
  const kept: Stretch[] = [];
  bufferViews.forEach((one, i) => {
    const packed = Object.values(one.extensions ?? {}).filter((extension): extension is Stretch => extension?.byteLength !== undefined);
    const stretches = [one, ...packed].filter(({ buffer = 0 }) => buffer === 0);
    if (!pictures.has(i)) kept.push(...stretches);
    else if (stretches[0] === one) {
      const from = one.byteOffset ?? 0;
      // What comes after a gap stays at a multiple of four.
      const gap: [number, number] = [Math.ceil(from / 4) * 4, Math.floor((from + one.byteLength) / 4) * 4];
      if (gap[1] > gap[0]) gaps.push(gap);
      one.byteOffset = 0;
      one.byteLength = 0;
    }
  });
  gaps.sort((a, b) => a[0] - b[0]);
  /** The bytes of all gaps before each. */
  const before: number[] = [];
  const parts: Part[] = [];
  let [at, removed] = [0, 0];
  for (const [from, to] of gaps) {
    if (from < at || to > size) return null;
    before.push(removed);
    parts.push([start + at, start + from]);
    removed += to - from;
    at = to;
  }
  parts.push([start + at, start + size]);
  for (const stretch of kept) {
    const from = stretch.byteOffset ?? 0;
    // The first gap that ends after the start.
    let [low, high] = [0, gaps.length];
    while (low < high) {
      const middle = (low + high) >> 1;
      if (gaps[middle][1] > from) high = middle;
      else low = middle + 1;
    }
    if (low < gaps.length && gaps[low][0] < from + stretch.byteLength) return null; // a picture shares its bytes
    stretch.byteOffset = from - (before[low] ?? removed);
  }
  buffers[0].byteLength -= removed;

  const description = new TextEncoder().encode(JSON.stringify(json));
  const jsonLength = Math.ceil(description.length / 4) * 4;
  const out = new Uint8Array(jsonAt + jsonLength + CHUNK).fill(0x20);
  out.set(head.subarray(0, HEADER));
  out.set(description, jsonAt);
  const numbers = viewOf(out);
  numbers.setUint32(8, out.length + size - removed, true);
  numbers.setUint32(HEADER, jsonLength, true);
  numbers.setUint32(HEADER + 4, JSON_CHUNK, true);
  numbers.setUint32(jsonAt + jsonLength, size - removed, true);
  numbers.setUint32(jsonAt + jsonLength + 4, BINARY_CHUNK, true);
  return [out, ...parts];
}
