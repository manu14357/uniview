import { cadFontFiles } from './cadFonts';
import type { CadDrawingInfo, CadKind, CadScene, WorkerRequest, WorkerResponse } from './protocol';

let wasmUrlOverride: string | null = null;

/**
 * Serve the CAD engine (`cad_engine_bg.wasm`) from your own URL instead of
 * the copy bundled with the package, for example from a CDN. The engine for
 * SolidWorks drawings (`slddrw_bg.wasm`) is then expected next to it.
 */
export function setCadEngineUrl(url: string | null): void {
  wasmUrlOverride = url;
}

function wasmUrl(kind: CadKind): string {
  if (kind === 'slddrw') {
    if (wasmUrlOverride) return new URL('slddrw_bg.wasm', new URL(wasmUrlOverride, location.href)).href;
    return new URL('./solidworks/engine/slddrw_bg.wasm', import.meta.url).href;
  }
  return wasmUrlOverride ?? new URL('./engine/cad_engine_bg.wasm', import.meta.url).href;
}

type Pending = { resolve: (value: WorkerResponse) => void; reject: (error: Error) => void };

let worker: Worker | null = null;
const pending = new Map<number, Pending>();
let nextId = 1;

function resetWorker(reason: Error) {
  worker?.terminate();
  worker = null;
  for (const entry of pending.values()) entry.reject(reason);
  pending.clear();
}

function getWorker(): Worker {
  if (worker) return worker;
  const created = new Worker(new URL('./cad.worker.ts', import.meta.url), {
    type: 'module',
    name: 'uniview-cad',
  });
  created.onmessage = (event: MessageEvent<WorkerResponse>) => {
    const message = event.data;
    const entry = pending.get(message.id);
    if (!entry) return;
    pending.delete(message.id);
    if (message.type === 'error') {
      entry.reject(new Error(message.message));
      if (message.fatal) resetWorker(new Error('The CAD engine stopped and was restarted.'));
    } else {
      entry.resolve(message);
    }
  };
  created.onerror = (event) => {
    event.preventDefault();
    resetWorker(new Error(event.message || 'The CAD engine failed to start.'));
  };
  worker = created;
  return created;
}

/** The answer to the request sent under `id`. */
function answer(id: number): Promise<WorkerResponse> {
  return new Promise((resolve, reject) => pending.set(id, { resolve, reject }));
}

async function sceneAnswer(id: number): Promise<CadScene> {
  const response = await answer(id);
  if (response.type !== 'scene') throw new Error('Unexpected CAD engine response.');
  return response.scene;
}

/** Start the worker and load the engine, so that a file only has to be read. */
export function prepareCadEngine(kind: CadKind): void {
  getWorker().postMessage({ type: 'prepare', kind, wasmUrl: wasmUrl(kind) } satisfies WorkerRequest);
}

/** A drawing opened in the shared CAD worker. */
export class CadDocumentHandle {
  private closed = false;

  private constructor(
    private readonly docId: number,
    readonly info: CadDrawingInfo,
    readonly readMs: number,
    /** Model space, or the first layout that shows something. */
    readonly firstScene: Promise<CadScene>,
  ) {}

  /** Read a drawing. An `ArrayBuffer` is transferred to the worker. */
  static async open(bytes: ArrayBuffer | Blob, kind: CadKind): Promise<CadDocumentHandle> {
    const target = getWorker();
    const id = nextId++;
    const sceneId = nextId++;
    const opened = answer(id);
    const firstScene = sceneAnswer(sceneId);
    // Whoever awaits it sees a failure; one nobody awaits is no error.
    firstScene.catch(() => undefined);
    target.postMessage(
      { type: 'open', id, sceneId, bytes, kind, wasmUrl: wasmUrl(kind), fonts: cadFontFiles() } satisfies WorkerRequest,
      bytes instanceof Blob ? [] : [bytes],
    );
    try {
      const response = await opened;
      if (response.type !== 'opened') throw new Error('Unexpected CAD engine response.');
      return new CadDocumentHandle(response.docId, response.info, response.readMs, firstScene);
    } catch (error) {
      pending.delete(sceneId); // the file was not read, so no scene follows
      throw error;
    }
  }

  async compile(layout: string): Promise<CadScene> {
    if (this.closed) throw new Error('The drawing is closed.');
    const target = getWorker();
    const id = nextId++;
    const scene = sceneAnswer(id);
    target.postMessage({ type: 'compile', id, docId: this.docId, layout } satisfies WorkerRequest);
    return scene;
  }

  close(): void {
    if (this.closed) return;
    this.closed = true;
    worker?.postMessage({ type: 'close', docId: this.docId } satisfies WorkerRequest);
  }
}

/** A drawing being read before the viewer that shows it is on the page. */
export interface CadRead {
  kind: CadKind;
  opening: Promise<CadDocumentHandle>;
}

/** Reads started before the CAD viewer was shown, by the file's bytes. */
const started = new WeakMap<ArrayBuffer, CadRead>();

/** Start reading a drawing. Pass the result to {@link keepCadRead} or {@link dropCadRead}. */
export function startCadRead(bytes: ArrayBuffer | Blob, kind: CadKind): CadRead | null {
  if (typeof Worker === 'undefined') return null;
  const opening = CadDocumentHandle.open(bytes, kind);
  opening.catch(() => undefined); // reported by the viewer, if it is still shown
  return { kind, opening };
}

/** Leave a read for the viewer, which takes it with {@link takeCadRead}. */
export function keepCadRead(data: ArrayBuffer, read: CadRead): void {
  started.set(data, read);
}

/** Give up a read that no viewer will take. */
export function dropCadRead(read: CadRead): void {
  read.opening.then(
    (doc) => doc.close(),
    () => undefined,
  );
}

/** The read that was started for these bytes, once. */
export function takeCadRead(data: ArrayBuffer, kind: CadKind): Promise<CadDocumentHandle> | undefined {
  const read = started.get(data);
  if (!read) return undefined;
  started.delete(data);
  if (read.kind === kind) return read.opening;
  dropCadRead(read);
  return undefined;
}
