import { join } from './fileBytes';

/** No picture, and nothing else that is unpacked here, is larger. */
export const MOST_UNPACKED = 64 * 1024 * 1024;

export async function inflate(packed: Uint8Array, format: 'deflate' | 'deflate-raw'): Promise<Uint8Array | null> {
  const { readable, writable } = new DecompressionStream(format);
  const reader = readable.getReader();
  // Written directly: the stream of a Blob would first go through another process. What fails shows when reading.
  const writer = writable.getWriter();
  writer.write(packed as Uint8Array<ArrayBuffer>).catch(() => undefined);
  writer.close().catch(() => undefined);
  const pieces: Uint8Array[] = [];
  let size = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) return join(pieces);
      pieces.push(value);
      size += value.length;
      if (size > MOST_UNPACKED) {
        reader.cancel().catch(() => undefined);
        return null;
      }
    }
  } catch {
    return null; // damaged
  }
}

const FIRST_BITS = 9;
const CLEAR = 256;

/** Data packed by the old Unix program `compress`, as in some files of Creo. */
export function uncompress(packed: Uint8Array): Uint8Array | null {
  const mostBits = packed[2] & 0x1f;
  const restarts = (packed[2] & 0x80) !== 0;
  if (packed[0] !== 0x1f || packed[1] !== 0x9d || mostBits < FIRST_BITS || mostBits > 16) return null;
  let out = new Uint8Array(packed.length * 8);
  let size = 0;
  // Each code from here on stands for a stretch of what is written already.
  const firstCode = restarts ? CLEAR + 1 : CLEAR;
  let stretches: [start: number, length: number][] = [];
  let last: [start: number, length: number] | undefined;
  let bits = FIRST_BITS;
  /** Codes come in groups of eight, and a group is filled before their length changes. */
  let group = 3 * 8;
  let at = group;
  const setBits = (length: number) => {
    at = group = group + Math.ceil((at - group) / (bits * 8)) * bits * 8;
    bits = length;
  };
  while (at + bits <= packed.length * 8) {
    const byte = at >> 3;
    const code = ((packed[byte] | (packed[byte + 1] << 8) | (packed[byte + 2] << 16)) >> (at & 7)) & ((1 << bits) - 1);
    at += bits;
    if (restarts && code === CLEAR) {
      setBits(FIRST_BITS);
      stretches = [];
      last = undefined;
      continue;
    }
    // A code may also be the one that is about to be made: the last stretch and its first byte.
    const isNext = code - firstCode === stretches.length;
    const from: typeof last = code < CLEAR ? [0, 1] : isNext ? last && [last[0], last[1] + 1] : stretches[code - firstCode];
    if (!from) return null;
    const length = from[1];
    if (size + length > out.length) {
      if (size + length > MOST_UNPACKED) return null;
      const larger = new Uint8Array((size + length) * 2);
      larger.set(out);
      out = larger;
    }
    if (code < CLEAR) out[size] = code;
    else for (let i = 0; i < length; i++) out[size + i] = out[from[0] + i];
    if (last && firstCode + stretches.length < 1 << mostBits) stretches.push([last[0], last[1] + 1]);
    last = [size, length];
    size += length;
    if (firstCode + stretches.length === 1 << bits && bits < mostBits) setBits(bits + 1);
  }
  return out.subarray(0, size);
}
