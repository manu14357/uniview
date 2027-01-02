import type { Gather } from '../shared/format';
import type { ModelScene } from '../shared/protocol';

/** Files that are asked for at the same time. */
const AT_ONCE = 8;
/** Files that name files, one after another. */
const MOST_ROUNDS = 24;
const MOST_FILES = 5000;
/** The engine needs all of them in its memory at once. */
const MOST_BYTES = 1e9;

const IS_SCENE = /\.usd[acz]?$/i;

/**
 * The files of a scene as one package, the first being the scene itself: a zip
 * archive that packs nothing, as `.usdz` files are.
 */
export function packed(files: ReadonlyMap<string, ArrayBuffer>): ArrayBuffer {
  const names = [...files].map(([name, data]) => ({ name: new TextEncoder().encode(name), data: new Uint8Array(data), start: 0 }));
  const size = names.reduce((sum, { name, data }) => sum + 30 + 46 + 2 * name.length + data.length, 22);
  const out = new Uint8Array(size);
  const view = new DataView(out.buffer);
  let at = 0;
  for (const file of names) {
    file.start = at;
    view.setUint32(at, 0x04034b50, true);
    view.setUint32(at + 18, file.data.length, true);
    view.setUint32(at + 22, file.data.length, true);
    view.setUint16(at + 26, file.name.length, true);
    out.set(file.name, at + 30);
    out.set(file.data, at + 30 + file.name.length);
    at += 30 + file.name.length + file.data.length;
  }
  const directory = at;
  for (const { name, data, start } of names) {
    view.setUint32(at, 0x02014b50, true);
    view.setUint32(at + 20, data.length, true);
    view.setUint32(at + 24, data.length, true);
    view.setUint16(at + 28, name.length, true);
    view.setUint32(at + 42, start, true);
    out.set(name, at + 46);
    at += 46 + name.length;
  }
  view.setUint32(at, 0x06054b50, true);
  view.setUint16(at + 8, names.length, true);
  view.setUint16(at + 10, names.length, true);
  view.setUint32(at + 12, at - directory, true);
  view.setUint32(at + 16, directory, true);
  return out.buffer;
}

const missingIn = ({ info }: ModelScene) =>
  new Set(info.nodes.flatMap(({ missing }) => (missing && IS_SCENE.test(missing) ? [missing] : [])));

/**
 * The files of an OpenUSD scene add to one another: one can move, paint or
 * leave out what another one holds, and takes only a part of it. So they are
 * read together, again and again until none names one that is not there yet.
 */
export const gather: Gather = async (scene, name, own, { read, open, onProgress }) => {
  let bytes = own.byteLength;
  const files = new Map([[name, own]]);
  const asked = new Set<string>();
  for (let round = 0; round < MOST_ROUNDS; round++) {
    const wanted = [...missingIn(scene)].filter((file) => !asked.has(file)).slice(0, MOST_FILES - asked.size);
    if (wanted.length === 0) break;
    wanted.forEach((file) => asked.add(file));
    const before = files.size;
    const waiting = [...wanted];
    let done = asked.size - wanted.length;
    const next = async () => {
      for (let file = waiting.shift(); file !== undefined; file = waiting.shift()) {
        const data = bytes < MOST_BYTES ? await read(file) : null;
        if (data && bytes + data.byteLength <= MOST_BYTES) {
          bytes += data.byteLength;
          files.set(file, data);
        }
        onProgress?.(++done, asked.size);
      }
    };
    await Promise.all(Array.from({ length: Math.min(AT_ONCE, wanted.length) }, next));
    if (files.size === before) break;
    // What is there so far is better than nothing.
    const whole = await open(packed(files)).catch(() => null);
    if (!whole) break;
    scene = whole;
  }
  return { scene, asked };
};
