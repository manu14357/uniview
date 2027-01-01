import { urlOf } from '../api';
import type { Entry } from '../entry';

/** Larger files are not read only to compare them. */
export const MOST_COMPARED = 64 * 1024 * 1024;

export type Sameness = 'same' | 'different' | 'too-large' | 'unknown';

/** Two lists of bytes, four at a time. */
export function isSameBytes(one: ArrayBuffer, other: ArrayBuffer): boolean {
  if (one.byteLength !== other.byteLength) return false;
  const whole = one.byteLength >> 2;
  const [a, b] = [new Int32Array(one, 0, whole), new Int32Array(other, 0, whole)];
  for (let i = 0; i < whole; i++) if (a[i] !== b[i]) return false;
  const [c, d] = [new Uint8Array(one, whole * 4), new Uint8Array(other, whole * 4)];
  return c.every((byte, i) => byte === d[i]);
}

/** Whether two files have the same in them, whatever they are called. Only files of the same size are read for it. */
export async function compareContent([one, other]: readonly [Entry, Entry], signal: AbortSignal): Promise<Sameness> {
  if (one.isFolder || other.isFolder) return 'unknown';
  if (one.size !== other.size) return 'different';
  if (one.size > MOST_COMPARED) return 'too-large';
  const read = async (entry: Entry) => {
    const response = await fetch(urlOf(entry), { signal });
    if (!response.ok) throw new Error('The file could not be read.');
    return response.arrayBuffer();
  };
  const [a, b] = await Promise.all([read(one), read(other)]);
  return isSameBytes(a, b) ? 'same' : 'different';
}
