/// <reference lib="webworker" />
import { ENGINES, type Engine } from '../engines';
import { NEEDS_EXACT, type ModelInfo, type ModelScene, type WorkerRequest, type WorkerResponse } from './protocol';

declare const self: DedicatedWorkerGlobalScope;

const ready = new Map<string, Promise<Engine>>();
const warm = new Set<string>();

function post(message: WorkerResponse, transfer: Transferable[] = []) {
  self.postMessage(message, transfer);
}

function load(name: string, wasmUrl: string): Promise<Engine> {
  let engine = ready.get(name);
  if (!engine) {
    engine = ENGINES[name]().then(async (loaded) => {
      await loaded.default({ module_or_path: wasmUrl });
      return loaded;
    });
    engine.catch(() => ready.delete(name)); // a later file may find the network back
    ready.set(name, engine);
  }
  return engine;
}

/** Once per engine: from then on a file only takes the time to read it. */
function warmUp(name: string, engine: Engine) {
  if (warm.has(name)) return;
  warm.add(name);
  engine.warmUp?.();
}

const textOf = (error: unknown) => (error instanceof Error ? error.message : String(error));

async function read(message: WorkerRequest): Promise<ModelScene> {
  const bytes = new Uint8Array(message.bytes!);
  let engine = await load(message.engine, message.wasmUrl);
  let model;
  try {
    model = engine.open(bytes);
    warm.add(message.engine);
  } catch (error) {
    const text = textOf(error);
    if (!text.startsWith(NEEDS_EXACT)) throw error;
    if (!message.exact) throw new Error(text.slice(NEEDS_EXACT.length).trim());
    engine = await load(message.exact.engine, message.exact.wasmUrl);
    model = engine.open(bytes);
  }
  const scene = {
    info: JSON.parse(model.info()) as ModelInfo,
    vertices: model.takeVertices(),
    indices: model.takeIndices(),
    edges: model.takeEdges(),
    matrices: model.takeMatrices(),
    links: model.takeLinks(),
  } as ModelScene;
  model.free();
  return scene;
}

self.onmessage = async ({ data: message }: MessageEvent<WorkerRequest>) => {
  const { id } = message;
  try {
    if (message.type === 'prepare') {
      if (message.engine) warmUp(message.engine, await load(message.engine, message.wasmUrl));
      post({ type: 'ready', id });
      return;
    }
    const started = performance.now();
    const scene = await read(message);
    const readMs = performance.now() - started;
    const { vertices, indices, edges, matrices, links } = scene;
    post({ type: 'model', id, scene, readMs }, [vertices, indices, edges, matrices, links].map((a) => a.buffer));
  } catch (error) {
    // A trap (panic, out of memory) leaves the wasm instance unusable.
    const fatal = error instanceof WebAssembly.RuntimeError;
    const text = fatal ? 'The 3D engine stopped while reading this file.' : textOf(error);
    post({ type: 'error', id, message: text, fatal });
  }
};
