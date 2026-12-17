import { engineUrl } from '../engineUrls';
import type { ModelFormat } from './format';
import type { EngineMessage, ModelScene, WorkerRequest, WorkerResponse } from './protocol';

/** `bytes` of the file it has to read. */
type Pending = { bytes: number; resolve: (value: WorkerResponse) => void; reject: (error: Error) => void };

interface Reader {
  worker: Worker;
  pending: Map<number, Pending>;
  /** Engines it has, or is about to get. */
  engines: Set<string>;
  retire?: ReturnType<typeof setTimeout>;
}

/** Files read at the same time, each in a worker of its own. */
export const READERS = Math.max(1, Math.min(4, (globalThis.navigator?.hardwareConcurrency ?? 2) - 1));
/**
 * Bytes to read before another worker helps. Starting one takes as long as
 * reading this much, so that small parts are sooner read one after another.
 */
const WORTH_A_WORKER = 3e6;
/** The first worker stays; the others, and the memory they hold, go when unused. */
const IDLE_MS = 20_000;

const readers: Reader[] = [];
let nextId = 1;

function stop(reader: Reader, reason: Error) {
  clearTimeout(reader.retire);
  reader.worker.terminate();
  const at = readers.indexOf(reader);
  if (at >= 0) readers.splice(at, 1);
  for (const entry of reader.pending.values()) entry.reject(reason);
  reader.pending.clear();
}

function start(): Reader {
  const worker = new Worker(new URL('./model.worker.ts', import.meta.url), { type: 'module', name: 'uniview-model' });
  const reader: Reader = { worker, pending: new Map(), engines: new Set() };
  worker.onmessage = ({ data: message }: MessageEvent<WorkerResponse>) => {
    const entry = reader.pending.get(message.id);
    reader.pending.delete(message.id);
    if (message.type !== 'error') entry?.resolve(message);
    else {
      entry?.reject(new Error(message.message));
      if (message.fatal) stop(reader, new Error('The 3D engine stopped and was restarted.'));
    }
    if (reader.pending.size === 0 && readers.indexOf(reader) > 0) {
      reader.retire = setTimeout(() => stop(reader, new Error('The 3D engine was stopped.')), IDLE_MS);
    }
  };
  worker.onerror = (event) => {
    event.preventDefault();
    stop(reader, new Error(event.message || 'The 3D engine failed to start.'));
  };
  readers.push(reader);
  return reader;
}

const modules = new Map<string, Promise<WebAssembly.Module>>();

/** Compiled once: workers share the module, with what the browser has optimised of it. */
function compile(engine: string): Promise<WebAssembly.Module> {
  let module = modules.get(engine);
  if (!module) {
    const get = async () => {
      const response = await fetch(engineUrl(engine));
      if (!response.ok) throw new Error(`The 3D engine could not be loaded (HTTP ${response.status}).`);
      // Streaming only works when the server names the right type.
      return response.headers.get('content-type')?.startsWith('application/wasm')
        ? WebAssembly.compileStreaming(response)
        : WebAssembly.compile(await response.arrayBuffer());
    };
    module = get();
    module.catch(() => modules.delete(engine)); // a later file may find the network back
    modules.set(engine, module);
  }
  return module;
}

/** Sends a worker an engine it does not have. */
function equip(reader: Reader, engine: string) {
  if (reader.engines.has(engine)) return;
  reader.engines.add(engine);
  compile(engine).then(
    (module) => reader.worker.postMessage({ type: 'engine', engine, module } satisfies EngineMessage),
    (cause) => {
      reader.engines.delete(engine);
      const error = cause instanceof Error ? cause.message : String(cause);
      reader.worker.postMessage({ type: 'engine', engine, error } satisfies EngineMessage);
    },
  );
}

const load = (reader: Reader) => [...reader.pending.values()].reduce((sum, { bytes }) => sum + bytes, 0);

/** The least busy worker, or a new one if that has much to read. */
function pick(): Reader {
  if (readers.length === 0) return start();
  const least = readers.reduce((best, reader) => (load(reader) < load(best) ? reader : best));
  return load(least) > WORTH_A_WORKER && readers.length < READERS ? start() : least;
}

function ask(request: Omit<WorkerRequest, 'id'>, transfer: Transferable[] = []): Promise<WorkerResponse> {
  const id = nextId++;
  const reader = pick();
  clearTimeout(reader.retire);
  const answer = new Promise<WorkerResponse>((resolve, reject) =>
    reader.pending.set(id, { bytes: request.bytes?.byteLength ?? 0, resolve, reject }),
  );
  reader.worker.postMessage({ ...request, id } satisfies WorkerRequest, transfer);
  if (request.engine) equip(reader, request.engine);
  return answer;
}

/** Read a 3D file in a worker. `bytes` is transferred. */
export async function openModel({ engine, exact }: ModelFormat, fileName: string, bytes: ArrayBuffer) {
  const request: Omit<WorkerRequest, 'id'> = { type: 'open', engine, fileName, bytes };
  if (exact) request.exact = { engine: exact, wasmUrl: engineUrl(exact) };
  const response = await ask(request, [bytes]);
  if (response.type !== 'model') throw new Error('Unexpected 3D engine response.');
  return response as { scene: ModelScene; readMs: number };
}

/** Start a worker and load an engine, if one is given, so that a file only has to be read. */
export async function prepareModelEngine(engine?: string): Promise<void> {
  await ask({ type: 'prepare', engine: engine ?? '', fileName: '' });
}
