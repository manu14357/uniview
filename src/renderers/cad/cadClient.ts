import type { CadDrawingInfo, CadScene, WorkerRequest, WorkerResponse } from './protocol';

let wasmUrlOverride: string | null = null;

/**
 * Serve the CAD engine (`cad_engine_bg.wasm`) from your own URL instead of
 * the copy bundled with the package, for example from a CDN.
 */
export function setCadEngineUrl(url: string | null): void {
  wasmUrlOverride = url;
}

function wasmUrl(): string {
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

type Request = WorkerRequest extends infer R ? (R extends { id: number } ? Omit<R, 'id'> : never) : never;

function request(message: Request, transfer: Transferable[] = []): Promise<WorkerResponse> {
  const target = getWorker();
  const id = nextId++;
  return new Promise((resolve, reject) => {
    pending.set(id, { resolve, reject });
    target.postMessage({ ...message, id } as WorkerRequest, transfer);
  });
}

/** A drawing opened in the shared CAD worker. */
export class CadDocumentHandle {
  private closed = false;

  private constructor(
    private readonly docId: number,
    readonly info: CadDrawingInfo,
    readonly readMs: number,
  ) {}

  /** Read a DWG or DXF file. `bytes` is transferred to the worker. */
  static async open(bytes: ArrayBuffer, isDxf: boolean): Promise<CadDocumentHandle> {
    const response = await request({ type: 'open', bytes, isDxf, wasmUrl: wasmUrl() }, [bytes]);
    if (response.type !== 'opened') throw new Error('Unexpected CAD engine response.');
    return new CadDocumentHandle(response.docId, response.info, response.readMs);
  }

  async compile(layout: string): Promise<CadScene> {
    if (this.closed) throw new Error('The drawing is closed.');
    const response = await request({ type: 'compile', docId: this.docId, layout });
    if (response.type !== 'scene') throw new Error('Unexpected CAD engine response.');
    return response.scene;
  }

  close(): void {
    if (this.closed) return;
    this.closed = true;
    worker?.postMessage({ type: 'close', docId: this.docId } satisfies WorkerRequest);
  }
}
