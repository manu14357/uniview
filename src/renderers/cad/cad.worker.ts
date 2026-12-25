/// <reference lib="webworker" />
import initDwg, { Drawing, warm_up } from './engine/cad_engine.js';
import initSolidWorks, { SolidWorksDrawing } from './solidworks/engine/slddrw.js';
import initInventor, { InventorDrawing } from './inventor/engine/idw.js';
import { addFonts } from './cadFonts';
import { compileFirst, compileScene, type DrawingReader } from './packScene';
import type { CadDrawingInfo, CadKind, CadPicture, CadScene, WorkerRequest, WorkerResponse } from './protocol';

declare const self: DedicatedWorkerGlobalScope;

/**
 * Built-in drawings to open before the engine counts as warm. Browsers
 * optimise a function after it has run for a while, so one is not enough.
 */
const WARM_UP_RUNS = 16;

interface Engine {
  init: (options: { module_or_path: string }) => Promise<unknown>;
  ready: Promise<unknown> | null;
}

const DWG_ENGINE: Engine = { init: initDwg, ready: null };

const READERS: Record<CadKind, { engine: Engine; open: (bytes: Uint8Array) => DrawingReader }> = {
  dwg: { engine: DWG_ENGINE, open: (bytes) => new Drawing(bytes, false) },
  dxf: { engine: DWG_ENGINE, open: (bytes) => new Drawing(bytes, true) },
  slddrw: { engine: { init: initSolidWorks, ready: null }, open: (bytes) => new SolidWorksDrawing(bytes) },
  idw: { engine: { init: initInventor, ready: null }, open: (bytes) => new InventorDrawing(bytes) },
};

let warmUpsLeft = WARM_UP_RUNS;
let warmUpTimer = 0;
const drawings = new Map<number, DrawingReader>();
let nextDocId = 1;

function post(message: WorkerResponse, transfer: Transferable[] = []) {
  self.postMessage(message, transfer);
}

function describe(error: unknown): string {
  if (error instanceof Error) return error.message;
  return typeof error === 'string' ? error : 'Unknown CAD engine error';
}

function load(engine: Engine, wasmUrl: string): Promise<unknown> {
  const init = () => engine.init({ module_or_path: wasmUrl });
  // Twice, as a download can break off.
  engine.ready ??= init().catch(init).catch((error: unknown) => {
    engine.ready = null; // a later file may find the network back
    throw error;
  });
  return engine.ready;
}

/** One run per task, so a file that arrives in between is served next. */
function scheduleWarmUp() {
  clearTimeout(warmUpTimer);
  if (warmUpsLeft <= 0) return;
  warmUpTimer = self.setTimeout(() => {
    warm_up(WARM_UP_RUNS - warmUpsLeft--);
    scheduleWarmUp();
  }, 0);
}

/** Decode a picture. One the browser does not know is left out of the drawing. */
async function decode(picture: CadPicture): Promise<CadPicture> {
  const image = await createImageBitmap(new Blob([picture.data]), { premultiplyAlpha: 'premultiply' }).catch(() => null);
  return { ...picture, data: new ArrayBuffer(0), image };
}

async function sendScene(id: number, scene: CadScene) {
  if (scene.pictures.length) scene.pictures = await Promise.all(scene.pictures.map(decode));
  const images = scene.pictures.flatMap((picture) => picture.image ?? []);
  post({ type: 'scene', id, scene }, [scene.segments, scene.points, scene.fills, scene.patterns.buffer, ...images]);
}

self.onmessage = async (event: MessageEvent<WorkerRequest>) => {
  const message = event.data;
  if (message.type === 'close') {
    drawings.get(message.docId)?.free();
    drawings.delete(message.docId);
    return;
  }
  if (message.type === 'prepare') {
    // A failure shows when a file is opened, which tries again.
    const { engine } = READERS[message.kind];
    const next = engine === DWG_ENGINE ? scheduleWarmUp : undefined;
    await load(engine, message.wasmUrl).then(next, () => undefined);
    return;
  }
  // Which request a failure answers.
  let id = message.id;
  try {
    if (message.type === 'open') {
      const { engine, open } = READERS[message.kind];
      clearTimeout(warmUpTimer);
      warmUpsLeft = 0; // real drawings warm the engine up from here on
      const source = message.bytes;
      const [bytes] = await Promise.all([
        source instanceof Blob ? source.arrayBuffer() : source,
        load(engine, message.wasmUrl),
      ]);
      const started = performance.now();
      const drawing = open(new Uint8Array(bytes));
      const readMs = performance.now() - started;
      await addFonts(drawing, message.fonts);
      const docId = nextDocId++;
      drawings.set(docId, drawing);
      const info = JSON.parse(drawing.info()) as CadDrawingInfo;
      post({ type: 'opened', id, docId, info, readMs });
      id = message.sceneId;
      await sendScene(id, compileFirst(drawing, info.layouts));
      return;
    }
    const drawing = drawings.get(message.docId);
    if (!drawing) throw new Error('The drawing is no longer open.');
    await sendScene(id, compileScene(drawing, message.layout));
  } catch (error) {
    // A trap (panic, out of memory) leaves the wasm instance unusable.
    const fatal = error instanceof WebAssembly.RuntimeError;
    post({ type: 'error', id, message: describe(error), fatal });
  }
};
