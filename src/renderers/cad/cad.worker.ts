/// <reference lib="webworker" />
import init, { Drawing } from './engine/cad_engine.js';
import { compileScene } from './packScene';
import type { CadDrawingInfo, WorkerRequest, WorkerResponse } from './protocol';

declare const self: DedicatedWorkerGlobalScope;

let ready: Promise<unknown> | null = null;
const drawings = new Map<number, Drawing>();
let nextDocId = 1;

function post(message: WorkerResponse, transfer: Transferable[] = []) {
  self.postMessage(message, transfer);
}

function describe(error: unknown): string {
  if (error instanceof Error) return error.message;
  return typeof error === 'string' ? error : 'Unknown CAD engine error';
}

self.onmessage = async (event: MessageEvent<WorkerRequest>) => {
  const message = event.data;
  if (message.type === 'close') {
    drawings.get(message.docId)?.free();
    drawings.delete(message.docId);
    return;
  }
  try {
    if (message.type === 'open') {
      ready ??= init({ module_or_path: message.wasmUrl });
      await ready;
      const started = performance.now();
      const drawing = new Drawing(new Uint8Array(message.bytes), message.isDxf);
      const readMs = performance.now() - started;
      const docId = nextDocId++;
      drawings.set(docId, drawing);
      const info = JSON.parse(drawing.info()) as CadDrawingInfo;
      post({ type: 'opened', id: message.id, docId, info, readMs });
      return;
    }
    const drawing = drawings.get(message.docId);
    if (!drawing) throw new Error('The drawing is no longer open.');
    const scene = compileScene(drawing, message.layout);
    post({ type: 'scene', id: message.id, scene }, [
      scene.segments,
      scene.points,
      scene.fills,
      scene.patterns.buffer,
    ]);
  } catch (error) {
    // A trap (panic, out of memory) leaves the wasm instance unusable.
    const fatal = error instanceof WebAssembly.RuntimeError;
    post({ type: 'error', id: message.id, message: describe(error), fatal });
  }
};
