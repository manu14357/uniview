import { loadSource } from '../core/loadSource';
import type { FileSource, SupportedFormat } from '../core/types';
import { engineFor } from '../renderers/model/formats';
import { openModel } from '../renderers/model/shared/modelClient';
import { ModelView } from '../renderers/model/shared/ModelView';
import { modelPalette } from '../renderers/model/shared/palette';
import { shownNodes } from '../renderers/model/shared/parts';
import type { ModelScene } from '../renderers/model/shared/protocol';
import { recallPart } from '../renderers/model/shared/recall';
import { contentOf, type SavedImage } from './picture';
import type { ModelPreview } from './readPreview';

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

async function draw(scene: ModelScene, theme: 'light' | 'dark'): Promise<SavedImage | null> {
  const { meshes, nodes } = scene.info;
  // Without the parts that are in other files, the picture would show another thing than the file is.
  if (meshes.length === 0 || nodes.some(({ missing }) => missing)) return null;
  const host = document.createElement('div');
  host.style.cssText = `position:fixed;left:-9999px;top:0;width:${WIDTH}px;height:${HEIGHT}px;overflow:hidden;visibility:hidden`;
  document.body.append(host);
  let view: ModelView | undefined;
  try {
    view = new ModelView(host, modelPalette(theme));
    const shown = shownNodes(nodes, new Set(nodes.flatMap(({ hidden }, i) => (hidden ? [i] : []))));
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

/**
 * A picture of a model whose file holds none, drawn by the engine and the view
 * that also show the model. Both are given back afterwards, and nothing is
 * kept. `null` if there is nothing to draw, as for an assembly of other files.
 */
export function drawPicture(
  file: FileSource,
  { name, format }: ModelPreview,
  { fileName, explicit, theme, signal }: { fileName?: string; explicit?: SupportedFormat; theme: 'light' | 'dark'; signal: AbortSignal },
): Promise<SavedImage | null> {
  return inTurn(signal, async () => {
    const recall = recallPart(fileName, explicit);
    const { data, large } = await loadSource(file, { fileName: name, signal, isKnown: recall.isKnown });
    if (recall.found) return draw(recall.found.scene, theme);
    // The worker takes the bytes, so bytes of the page are copied.
    const isOwn = typeof file === 'string' || file instanceof Blob;
    const { scene } = await openModel(engineFor(format, data), name, large ?? (isOwn ? data : data.slice(0)), undefined, undefined, signal);
    signal.throwIfAborted();
    return draw(scene, theme);
  });
}
