import { engineUrl } from '../engineUrls';
import { joinShares } from './assembly';
import type { ModelFormat } from './format';
import type { EngineMessage, WorkerRequest, WorkerResponse } from './protocol';

type Shares = (shares: ArrayBuffer[]) => void;
/** `cost` is the size of the file it has to read. */
type Pending = { cost: number; resolve: (value: WorkerResponse) => void; reject: (error: Error) => void; onShares?: Shares };

interface Reader {
  worker: Worker;
  pending: Map<number, Pending>;
  /** Engines it has, or is about to get. */
  engines: Set<string>;
  retire?: ReturnType<typeof setTimeout>;
}

/** Files read at the same time, each in a worker of its own. */
export const READERS = Math.max(1, Math.min(8, (globalThis.navigator?.hardwareConcurrency ?? 2) - 1));
/**
 * Bytes to read before another worker helps. Starting one takes as long as
 * reading this much, so that small parts are sooner read one after another.
 */
const WORTH_A_WORKER = 3e6;
/** The first worker stays; the others, and the memory they hold, go when unused. */
const IDLE_MS = 20_000;
/** An engine cannot give memory back. A worker that holds more than this is replaced by a new one. */
const MOST_IDLE_MEMORY = 300e6;
/** Engines that can give shares of a file to other workers, and how many bytes are worth another worker. */
const SHARED: Record<string, number> = { step: 1.5e6 };
/** Drawing a share takes as long as reading a file of about so many times its size. */
const SHARE_COST = 20;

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
    if (message.type === 'shares') {
      entry?.onShares?.(message.shares);
      return;
    }
    reader.pending.delete(message.id);
    if (message.type !== 'error') entry?.resolve(message);
    else {
      entry?.reject(new Error(message.message));
      if (message.fatal) stop(reader, new Error('The 3D engine stopped and was restarted.'));
    }
    if (reader.pending.size === 0 && message.type === 'model' && message.memory > MOST_IDLE_MEMORY) {
      const isLast = readers.length === 1;
      stop(reader, new Error('The 3D engine was stopped.'));
      if (isLast) reader.engines.forEach((engine) => equip(readers[0] ?? start(), engine));
    } else if (reader.pending.size === 0 && readers.indexOf(reader) > 0) {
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

const load = (reader: Reader) => [...reader.pending.values()].reduce((sum, { cost }) => sum + cost, 0);

/** The least busy worker, or a new one if that has much to read. */
function pick(): Reader {
  if (readers.length === 0) return start();
  const least = readers.reduce((best, reader) => (load(reader) < load(best) ? reader : best));
  return load(least) > WORTH_A_WORKER && readers.length < READERS ? start() : least;
}

function send(reader: Reader, request: Omit<WorkerRequest, 'id'>, onShares?: Shares): Promise<WorkerResponse> {
  const id = nextId++;
  const size = request.bytes?.byteLength ?? 0;
  const cost = request.type === 'share' ? size * SHARE_COST : size;
  clearTimeout(reader.retire);
  const answer = new Promise<WorkerResponse>((resolve, reject) =>
    reader.pending.set(id, { cost, resolve, reject, onShares }),
  );
  reader.worker.postMessage({ ...request, id } satisfies WorkerRequest, request.bytes ? [request.bytes] : []);
  if (request.engine) equip(reader, request.engine);
  return answer;
}

/** Counts the workers with nothing to do besides `reader`, up to `most`. New ones are started and get the engine. */
function helpersFor(engine: string, most: number, reader: Reader): number {
  const idle = readers.filter((other) => other !== reader && other.pending.size === 0).slice(0, most);
  while (idle.length < most && readers.length < READERS) idle.push(start());
  for (const helper of idle) {
    if (!helper.engines.has(engine)) send(helper, { type: 'prepare', engine, fileName: '' }).catch(() => undefined);
  }
  return idle.length;
}

async function sceneOf(answer: Promise<WorkerResponse>) {
  const response = await answer;
  if (response.type !== 'model') throw new Error('Unexpected 3D engine response.');
  return response;
}

/**
 * Read a 3D file in a worker, and a large one in several where the engine can
 * do that. `bytes` is transferred.
 */
export async function openModel({ engine, exact }: ModelFormat, fileName: string, bytes: ArrayBuffer) {
  const started = performance.now();
  const request: Omit<WorkerRequest, 'id'> = { type: 'open', engine, fileName, bytes };
  if (exact) request.exact = { engine: exact, wasmUrl: engineUrl(exact) };
  const reader = pick();
  const worth = engine in SHARED ? Math.floor(bytes.byteLength / SHARED[engine]) : 0;
  const shares: ReturnType<typeof sceneOf>[] = [];
  // The workers start, and get the engine, while this one reads.
  const others = worth > 0 ? helpersFor(engine, Math.min(worth, READERS - 1), reader) : 0;
  if (others > 0) request.helpers = others;
  const reading = send(reader, request, (parts) => {
    for (const part of parts) shares.push(sceneOf(send(pick(), { type: 'share', engine, fileName, bytes: part })));
    for (const share of shares) share.catch(() => undefined); // reported below
  });
  const own = await sceneOf(reading);
  if (shares.length === 0) return { scene: own.scene, readMs: own.readMs };
  const drawn = await Promise.all(shares);
  return { scene: joinShares([own.scene, ...drawn.map(({ scene }) => scene)]), readMs: performance.now() - started };
}

/** Start a worker and load an engine, if one is given, so that a file only has to be read. */
export async function prepareModelEngine(engine?: string): Promise<void> {
  await send(pick(), { type: 'prepare', engine: engine ?? '', fileName: '' });
}
