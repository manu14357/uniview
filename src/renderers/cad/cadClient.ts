import { cadFontFiles } from './cadFonts';
import type { CadDrawingInfo, CadKind, CadScene, WorkerRequest, WorkerResponse } from './protocol';

let wasmUrlOverride: string | null = null;

/**
 * Serve the CAD engine (`cad_engine_bg.wasm`) from your own URL instead of
 * the copy bundled with the package, for example from a CDN. The engines for
 * SolidWorks and Inventor drawings (`slddrw_bg.wasm` and `idw_bg.wasm`) are
 * then expected next to it.
 */
export function setCadEngineUrl(url: string | null): void {
  wasmUrlOverride = url;
}

function wasmUrl(kind: CadKind): string {
  if (kind === 'slddrw' || kind === 'idw') {
    if (wasmUrlOverride) return new URL(`${kind}_bg.wasm`, new URL(wasmUrlOverride, location.href)).href;
    // Each in full, as bundlers look for them.
    return kind === 'slddrw'
      ? new URL('./solidworks/engine/slddrw_bg.wasm', import.meta.url).href
      : new URL('./inventor/engine/idw_bg.wasm', import.meta.url).href;
  }
  return wasmUrlOverride ?? new URL('./engine/cad_engine_bg.wasm', import.meta.url).href;
}

type Pending = { resolve: (value: WorkerResponse) => void; reject: (error: Error) => void };

/** How long a worker may go on with a drawing that was closed before another one takes over. */
export const GRACE_MS = 100;

let nextId = 1;
/** Reads the next drawing. */
let current: CadWorker | null = null;

const aborted = () => new DOMException('The drawing was closed.', 'AbortError');

/**
 * A worker with the CAD engines and the drawings that are open in it. A read
 * cannot be interrupted: a worker that is busy with a closed drawing is
 * replaced, and ends once nobody needs what else it has.
 */
class CadWorker {
  /** Stopped: its drawings are gone. */
  isGone = false;
  /** Drawings that are open in it. */
  drawings = 0;
  private readonly worker: Worker;
  private readonly pending = new Map<number, Pending>();
  /** Requests given up that it may still work on, each with all ids it is answered under. */
  private readonly givenUp = new Set<number[]>();
  private timer: ReturnType<typeof setTimeout> | undefined;
  private waiting: (() => void)[] = [];

  constructor() {
    this.worker = new Worker(new URL('./cad.worker.ts', import.meta.url), { type: 'module', name: 'uniview-cad' });
    this.worker.onmessage = ({ data }: MessageEvent<WorkerResponse>) => this.receive(data);
    this.worker.onerror = (event) => {
      event.preventDefault();
      this.stop(new Error(event.message || 'The CAD engine failed to start.'));
    };
  }

  post(message: WorkerRequest, transfer: Transferable[] = []): void {
    if (!this.isGone) this.worker.postMessage(message, transfer);
  }

  /** The answer to the request sent under `id`. */
  answer(id: number): Promise<WorkerResponse> {
    return new Promise((resolve, reject) => this.pending.set(id, { resolve, reject }));
  }

  async scene(id: number): Promise<CadScene> {
    const response = await this.answer(id);
    if (response.type !== 'scene') throw new Error('Unexpected CAD engine response.');
    return response.scene;
  }

  /** No answer follows under this id. */
  forget(id: number): void {
    this.pending.delete(id);
    this.endIfUnused();
  }

  /** Nobody waits for this request any more. */
  giveUp(ids: number[]): void {
    const open = ids.map((id) => this.pending.get(id)).filter((entry) => entry !== undefined);
    if (open.length === 0) return;
    for (const id of ids) this.pending.delete(id);
    for (const entry of open) entry.reject(aborted());
    this.givenUp.add(ids);
    this.timer ??= setTimeout(() => this.retire(), GRACE_MS);
  }

  /** Until it is done with what was given up, or replaced. */
  async free(): Promise<void> {
    if (this.givenUp.size > 0 && current === this) await new Promise<void>((resolve) => this.waiting.push(resolve));
  }

  closed(docId: number): void {
    this.drawings--;
    this.post({ type: 'close', docId });
    this.endIfUnused();
  }

  private receive(message: WorkerResponse) {
    const entry = this.pending.get(message.id);
    this.pending.delete(message.id);
    // Nobody will close a drawing that nobody waited for.
    if (message.type === 'opened' && !entry) this.post({ type: 'close', docId: message.docId });
    if (message.type !== 'opened') {
      for (const ids of this.givenUp) if (ids.includes(message.id)) this.givenUp.delete(ids);
      if (this.givenUp.size === 0) this.settle();
    }
    if (message.type !== 'error') entry?.resolve(message);
    else {
      entry?.reject(new Error(message.message));
      if (message.fatal) this.stop(new Error('The CAD engine stopped and was restarted.'));
    }
    this.endIfUnused();
  }

  private settle() {
    clearTimeout(this.timer);
    this.timer = undefined;
    for (const resolve of this.waiting.splice(0)) resolve();
  }

  /** Leaves the next drawings to another worker. */
  private retire() {
    if (current === this) current = null;
    this.settle();
    this.endIfUnused();
  }

  private endIfUnused() {
    if (current !== this && this.drawings === 0 && this.pending.size === 0) this.stop(aborted());
  }

  private stop(reason: Error) {
    if (this.isGone) return;
    this.isGone = true;
    this.worker.terminate();
    if (current === this) current = null;
    this.settle();
    for (const entry of this.pending.values()) entry.reject(reason);
    this.pending.clear();
  }
}

/** Start the worker and load the engine, so that a file only has to be read. */
export function prepareCadEngine(kind: CadKind): void {
  current ??= new CadWorker();
  current.post({ type: 'prepare', kind, wasmUrl: wasmUrl(kind) });
}

/** A drawing opened in a CAD worker. */
export class CadDocumentHandle {
  private closed = false;
  /** Requests for layouts that are being compiled. */
  private readonly compiling = new Set<number>();

  private constructor(
    private readonly worker: CadWorker,
    private readonly docId: number,
    readonly info: CadDrawingInfo,
    readonly readMs: number,
    /** Model space, or the first layout that shows something. */
    readonly firstScene: Promise<CadScene>,
    sceneId: number,
  ) {
    worker.drawings++;
    this.follow(sceneId, firstScene);
  }

  private follow(id: number, scene: Promise<CadScene>) {
    const done = () => this.compiling.delete(id);
    this.compiling.add(id);
    scene.then(done, done);
  }

  /** The engine stopped, perhaps with another drawing: this one has to be opened again. */
  get isGone(): boolean {
    return this.worker.isGone;
  }

  /** Read a drawing. An `ArrayBuffer` is transferred to the worker. `signal` gives the read up. */
  static async open(bytes: ArrayBuffer | Blob, kind: CadKind, signal?: AbortSignal): Promise<CadDocumentHandle> {
    if (current) await current.free();
    if (signal?.aborted) throw aborted();
    const worker = (current ??= new CadWorker());
    const id = nextId++;
    const sceneId = nextId++;
    const opened = worker.answer(id);
    const firstScene = worker.scene(sceneId);
    const giveUp = () => worker.giveUp([id, sceneId]);
    signal?.addEventListener('abort', giveUp, { once: true });
    // Whoever awaits it sees a failure; one nobody awaits is no error.
    firstScene.catch(() => undefined).finally(() => signal?.removeEventListener('abort', giveUp));
    worker.post(
      { type: 'open', id, sceneId, bytes, kind, wasmUrl: wasmUrl(kind), fonts: cadFontFiles() },
      bytes instanceof Blob ? [] : [bytes],
    );
    try {
      const response = await opened;
      if (response.type !== 'opened') throw new Error('Unexpected CAD engine response.');
      return new CadDocumentHandle(worker, response.docId, response.info, response.readMs, firstScene, sceneId);
    } catch (error) {
      worker.forget(sceneId); // the file was not read, so no scene follows
      throw error;
    }
  }

  async compile(layout: string): Promise<CadScene> {
    if (this.closed) throw new Error('The drawing is closed.');
    if (this.isGone) throw new Error('The CAD engine was restarted.');
    const id = nextId++;
    const scene = this.worker.scene(id);
    this.follow(id, scene);
    this.worker.post({ type: 'compile', id, docId: this.docId, layout });
    return scene;
  }

  close(): void {
    if (this.closed) return;
    this.closed = true;
    for (const id of this.compiling) this.worker.giveUp([id]);
    this.worker.closed(this.docId);
  }
}

/** A drawing being read before the viewer that shows it is on the page. */
export interface CadRead {
  kind: CadKind;
  opening: Promise<CadDocumentHandle>;
  controller: AbortController;
}

/** Reads started before the CAD viewer was shown, by the file's bytes. */
const started = new WeakMap<ArrayBuffer, CadRead>();

/** Start reading a drawing. Pass the result to {@link keepCadRead} or {@link dropCadRead}. */
export function startCadRead(bytes: ArrayBuffer | Blob, kind: CadKind): CadRead | null {
  if (typeof Worker === 'undefined') return null;
  const controller = new AbortController();
  const opening = CadDocumentHandle.open(bytes, kind, controller.signal);
  opening.catch(() => undefined); // reported by the viewer, if it is still shown
  return { kind, opening, controller };
}

/** Leave a read for the viewer, which takes it with {@link takeCadRead}. */
export function keepCadRead(data: ArrayBuffer, read: CadRead): void {
  started.set(data, read);
}

/** Give up a read, and close its drawing. A viewer may have it, as long as it closes with the file. */
export function dropCadRead(read: CadRead): void {
  read.controller.abort();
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
