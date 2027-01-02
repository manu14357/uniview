import { loadSource } from '../core/loadSource';
import type { FileSource, ResolveFile, SupportedFormat } from '../core/types';
import { engineFor, MODEL_FORMATS } from '../renderers/model/formats';
import { mergeParts, readParts } from '../renderers/model/shared/assembly';
import { partResolver } from '../renderers/model/shared/folder';
import { openModel } from '../renderers/model/shared/modelClient';
import { ModelView } from '../renderers/model/shared/ModelView';
import { modelPalette } from '../renderers/model/shared/palette';
import { shownNodes } from '../renderers/model/shared/parts';
import type { ModelScene } from '../renderers/model/shared/protocol';
import { recallPart } from '../renderers/model/shared/recall';
import { outlineOf } from './outline';
import { contentOf, type SavedImage } from './picture';
import { modelFile, withFile, type ModelFile } from './readPreview';

/** The size of a drawn picture in CSS pixels, before the empty space around the model is left out. */
const WIDTH = 640;
const HEIGHT = 480;
/** A list can show many files at once: the others wait. */
const MOST_AT_ONCE = 2;

let busy = 0;
const waiting: (() => void)[] = [];

async function inTurn<T>(signal: AbortSignal, work: () => Promise<T>): Promise<T> {
  if (busy >= MOST_AT_ONCE) await new Promise<void>((resolve) => waiting.push(resolve));
  else busy++;
  try {
    signal.throwIfAborted();
    return await work();
  } finally {
    // The next one takes this place.
    const next = waiting.shift();
    if (next) next();
    else busy--;
  }
}

/** Which nodes can be seen as the file has it. */
const shownIn = ({ info: { nodes } }: ModelScene) => shownNodes(nodes, new Set(nodes.flatMap(({ hidden }, i) => (hidden ? [i] : []))));

/** The scene without the names of files that only hidden parts are in. */
function onlyShown(scene: ModelScene): ModelScene {
  const shown = shownIn(scene);
  const nodes = scene.info.nodes.map((node, i) => (node.missing && !shown[i] ? { ...node, missing: undefined } : node));
  return { ...scene, info: { ...scene.info, nodes } };
}

const isMissing = ({ info }: ModelScene) => info.nodes.some(({ missing }) => missing);

async function draw(scene: ModelScene, theme: 'light' | 'dark'): Promise<SavedImage | null> {
  const { meshes } = scene.info;
  // Without the parts that are in other files, the picture would show another thing than the file is.
  if (meshes.length === 0 || isMissing(scene)) return null;
  const host = document.createElement('div');
  host.style.cssText = `position:fixed;left:-9999px;top:0;width:${WIDTH}px;height:${HEIGHT}px;overflow:hidden;visibility:hidden`;
  document.body.append(host);
  let view: ModelView | undefined;
  try {
    view = new ModelView(host, modelPalette(theme));
    const shown = shownIn(scene);
    view.setScene(scene);
    view.setParts(
      (node) => shown[node],
      () => false,
    );
    const image = await view.picture();
    const drawn = contentOf(image);
    if (!drawn) image.close();
    return drawn;
  } finally {
    view?.destroy(); // which leaves its canvas for the next view
    host.remove();
  }
}

/** So much is read for one picture. */
interface Allowance {
  bytes: number;
  files: number;
}

/** A JT file that is larger than this is read in part: its coarse shapes are enough. */
const LARGE_JT = 4e6;

interface ReadOptions {
  /** What the file is remembered by, besides its version. */
  fileName?: string;
  explicit?: SupportedFormat;
  left: Allowance;
  signal: AbortSignal;
}

/** Reads a model as far as a picture needs it, or gives `null` if that is more than allowed. */
async function read(source: FileSource, model: ModelFile, { fileName, explicit, left, signal }: ReadOptions): Promise<ModelScene | null> {
  const { name, format, size, identity } = model;
  const recall = recallPart(fileName, explicit);
  if (identity && (await recall.isKnown(identity, size))) return recall.found!.scene;
  let data: ArrayBuffer | null = null;
  if (format === 'jt' && size > LARGE_JT) {
    const most = left.bytes;
    data = await withFile(source, { signal, fileName: name, most }, ({ bytes }, head) => outlineOf(bytes, head, most, signal));
  }
  left.bytes -= data ? data.byteLength : size;
  if (left.bytes < 0) return null;
  const { data: start, large } = data ? { data } : await loadSource(source, { fileName: name, signal });
  return (await openModel(engineFor(format, start), name, large ?? start, undefined, undefined, signal)).scene;
}

/** Files of parts that are read at a time. */
const PARTS_AT_ONCE = 4;
const MOST_PARTS = 100;

/** Adds the parts that are in other files, or gives `null` if one of them is not there or they are too much. */
async function withParts(
  scene: ModelScene,
  file: FileSource,
  { name, format }: ModelFile,
  resolveFile: ResolveFile | undefined,
  left: Allowance,
  signal: AbortSignal,
) {
  const resolve = await partResolver(resolveFile, name);
  if (!resolve) return null;
  const own = MODEL_FORMATS.find(({ extensions, gather }) => gather && format in extensions);
  if (own?.gather) {
    const [gather, { data, large }] = await Promise.all([own.gather(), loadSource(file, { fileName: name, signal })]);
    if (large) return null;
    const read = async (path: string) => {
      const source = --left.files >= 0 ? await resolve(path.slice(path.lastIndexOf('/') + 1), { path }) : null;
      const loaded = source && (await loadSource(source, { fileName: path, signal }));
      if (!loaded || loaded.large || (left.bytes -= loaded.data.byteLength) < 0) return null;
      return loaded.data;
    };
    const open = async (bytes: ArrayBuffer) => onlyShown((await openModel(own, name, bytes, undefined, undefined, signal)).scene);
    ({ scene } = await gather(scene, name, data, { read: (path) => read(path).catch(() => null), open }));
    signal.throwIfAborted();
  }
  let isWhole = true;
  const readPart = async (file: string, path: string) => {
    const source = await resolve(file, { path });
    const model = source && (await modelFile(source, { fileName: file, most: left.bytes, signal }));
    return model ? read(source, model, { fileName: file, left, signal }) : null;
  };
  const partOf = async (file: string, path: string) => {
    // The first one that is not there ends it.
    const part = isWhole && --left.files >= 0 ? await readPart(file, path).catch(() => null) : null;
    isWhole &&= part !== null;
    return part && onlyShown(part);
  };
  const parts = await readParts(scene, partOf, PARTS_AT_ONCE);
  signal.throwIfAborted();
  return isWhole ? mergeParts(scene, parts) : null;
}

export interface DrawOptions {
  fileName?: string;
  explicit?: SupportedFormat;
  theme: 'light' | 'dark';
  /** For the parts of an assembly that are in other files. */
  resolveFile?: ResolveFile;
  /** So many bytes are read at the most. */
  most: number;
  signal: AbortSignal;
}

/**
 * A picture of a model whose file holds none, drawn by the engine and the view
 * that also show the model. Both are given back afterwards, and nothing is
 * kept. `null` if there is nothing to draw, or it takes too much to read.
 */
export function drawPicture(
  file: FileSource,
  model: ModelFile,
  { fileName, explicit, theme, resolveFile, most, signal }: DrawOptions,
): Promise<SavedImage | null> {
  // It is not among the remembered ones either, and need not wait for its turn.
  if (model.size > most && model.format !== 'jt' && !model.identity) return Promise.resolve(null);
  return inTurn(signal, async () => {
    const left = { bytes: most, files: MOST_PARTS };
    const own = await read(file, model, { fileName, explicit, left, signal });
    if (!own) return null;
    const scene = onlyShown(own);
    const whole = isMissing(scene) ? await withParts(scene, file, model, resolveFile, left, signal) : scene;
    signal.throwIfAborted();
    return whole && draw(whole, theme);
  });
}
