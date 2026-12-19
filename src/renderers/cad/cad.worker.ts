/// <reference lib="webworker" />
import init, { Drawing, warm_up } from './engine/cad_engine.js';
import { compileScene } from './packScene';
import type { CadDrawingInfo, CadScene, WorkerRequest, WorkerResponse } from './protocol';

declare const self: DedicatedWorkerGlobalScope;

/**
 * Built-in drawings to open before the engine counts as warm. Browsers
 * optimise a function after it has run for a while, so one is not enough.
 */
const WARM_UP_RUNS = 16;

let ready: Promise<unknown> | null = null;
let warmUpsLeft = WARM_UP_RUNS;
let warmUpTimer = 0;
const drawings = new Map<number, Drawing>();
let nextDocId = 1;

function post(message: WorkerResponse, transfer: Transferable[] = []) {
  self.postMessage(message, transfer);
}

function describe(error: unknown): string {
  if (error instanceof Error) return error.message;
  return typeof error === 'string' ? error : 'Unknown CAD engine error';
}

function load(wasmUrl: string): Promise<unknown> {
  ready ??= init({ module_or_path: wasmUrl }).catch((error: unknown) => {
    ready = null; // a later file may find the network back
    throw error;
  });
  return ready;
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

function sendScene(id: number, scene: CadScene) {
  post({ type: 'scene', id, scene }, [scene.segments, scene.points, scene.fills, scene.patterns.buffer]);
}

/**
 * Model space, or the first layout that shows something: the model space of
 * Inventor and Revit sheets only holds view references.
 */
function compileFirst(drawing: Drawing, layouts: string[]): CadScene {
  let scene = compileScene(drawing, layouts[0]);
  for (const layout of layouts.slice(1)) {
    if (scene.segmentCount + scene.fillCount + scene.pointCount > 0) break;
    scene = compileScene(drawing, layout);
  }
  return scene;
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
    await load(message.wasmUrl).then(scheduleWarmUp, () => undefined);
    return;
  }
  // Which request a failure answers.
  let id = message.id;
  try {
    if (message.type === 'open') {
      clearTimeout(warmUpTimer);
      warmUpsLeft = 0; // real drawings warm the engine up from here on
      const source = message.bytes;
      const [bytes] = await Promise.all([
        source instanceof Blob ? source.arrayBuffer() : source,
        load(message.wasmUrl),
      ]);
      const started = performance.now();
      const drawing = new Drawing(new Uint8Array(bytes), message.isDxf);
      const readMs = performance.now() - started;
      const docId = nextDocId++;
      drawings.set(docId, drawing);
      const info = JSON.parse(drawing.info()) as CadDrawingInfo;
      post({ type: 'opened', id, docId, info, readMs });
      id = message.sceneId;
      sendScene(id, compileFirst(drawing, info.layouts));
      return;
    }
    const drawing = drawings.get(message.docId);
    if (!drawing) throw new Error('The drawing is no longer open.');
    sendScene(id, compileScene(drawing, message.layout));
  } catch (error) {
    // A trap (panic, out of memory) leaves the wasm instance unusable.
    const fatal = error instanceof WebAssembly.RuntimeError;
    post({ type: 'error', id, message: describe(error), fatal });
  }
};
