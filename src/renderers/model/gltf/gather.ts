import type { Gather } from '../shared/format';

const HEADER = 12;
/** "JSON" and "FILE"; the engine knows the latter as a file that the document names. */
const JSON_CHUNK = 0x4e4f534a;
const FILE_CHUNK = 0x454c4946;

const padded = (length: number) => Math.ceil(length / 4) * 4;

/** A `.gltf` or `.glb` file with the files it names behind it, in its order. */
export function packed(own: ArrayBuffer, files: readonly ArrayBuffer[]): ArrayBuffer {
  const bytes = new Uint8Array(own);
  const isGlb = new DataView(own).getUint32(0, true) === 0x46546c67;
  const start = isGlb ? padded(bytes.length) : HEADER + 8 + padded(bytes.length);
  const out = new Uint8Array(files.reduce((sum, { byteLength }) => sum + 8 + padded(byteLength), start));
  const view = new DataView(out.buffer);
  if (isGlb) {
    out.set(bytes);
  } else {
    view.setUint32(0, 0x46546c67, true);
    view.setUint32(4, 2, true);
    view.setUint32(HEADER, padded(bytes.length), true);
    view.setUint32(HEADER + 4, JSON_CHUNK, true);
    out.fill(0x20, HEADER + 8, start);
    // A mark for the order of bytes at the start is no part of the JSON.
    const isMarked = bytes[0] === 0xef && bytes[1] === 0xbb && bytes[2] === 0xbf;
    out.set(isMarked ? bytes.subarray(3) : bytes, HEADER + 8);
  }
  let at = start;
  for (const file of files) {
    view.setUint32(at, padded(file.byteLength), true);
    view.setUint32(at + 4, FILE_CHUNK, true);
    out.set(new Uint8Array(file), at + 8);
    at += 8 + padded(file.byteLength);
  }
  view.setUint32(8, out.length, true);
  return out.buffer;
}

/** A `.gltf` file often has its geometry in a `.bin` file next to it. Without all of them there is nothing to see. */
export const gather: Gather = async (scene, _name, own, { read, open, onProgress }) => {
  const names = scene.info.nodes.flatMap(({ missing }) => (missing ? [missing] : []));
  const asked = new Set(names);
  if (asked.size === 0) return { scene, asked };
  let done = 0;
  const found = new Map<string, ArrayBuffer>();
  await Promise.all(
    [...asked].map(async (name) => {
      const data = await read(name);
      if (data) found.set(name, data);
      onProgress?.(++done, asked.size);
    }),
  );
  if (found.size < asked.size) return { scene, asked };
  return { scene: await open(packed(own, names.map((name) => found.get(name)!))), asked };
};
