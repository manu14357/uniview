/// <reference lib="webworker" />
import { ENGINES, type Engine } from '../engines';
import type { ModelInfo, ModelScene, WorkerRequest, WorkerResponse } from './protocol';

declare const self: DedicatedWorkerGlobalScope;

const ready = new Map<string, Promise<Engine>>();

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

self.onmessage = async ({ data: message }: MessageEvent<WorkerRequest>) => {
  const { id } = message;
  try {
    const engine = await load(message.engine, message.wasmUrl);
    if (message.type === 'prepare') {
      post({ type: 'ready', id });
      return;
    }
    const started = performance.now();
    const model = engine.open(new Uint8Array(message.bytes!));
    const scene = {
      info: JSON.parse(model.info()) as ModelInfo,
      vertices: model.takeVertices(),
      indices: model.takeIndices(),
      edges: model.takeEdges(),
      matrices: model.takeMatrices(),
      links: model.takeLinks(),
    } as ModelScene;
    model.free();
    const readMs = performance.now() - started;
    const { vertices, indices, edges, matrices, links } = scene;
    post({ type: 'model', id, scene, readMs }, [vertices, indices, edges, matrices, links].map((a) => a.buffer));
  } catch (error) {
    // A trap (panic, out of memory) leaves the wasm instance unusable.
    const fatal = error instanceof WebAssembly.RuntimeError;
    const message = fatal
      ? 'The 3D engine stopped while reading this file.'
      : error instanceof Error
        ? error.message
        : String(error);
    post({ type: 'error', id, message, fatal });
  }
};
