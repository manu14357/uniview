import type { LargeFile } from '../../../core/largeFile';
import { engineUrl } from '../engineUrls';
import { Growing } from './assembly';
import type { ModelFormat } from './format';
import {
  ONE_BY_ONE,
  type EngineMessage,
  type LastPieceMessage,
  type MeshRange,
  type ModelBlock,
  type ModelScene,
  type PieceMessage,
  type SimplifyRequest,
  type WorkerRequest,
  type WorkerResponse,
} from './protocol';
import type { SimpleBlock } from './simplify';

/** Gets what comes before the answer. */
type OnPart = (message: Extract<WorkerResponse, { type: 'look' | 'shares' }>) => void;
/** `cost` is the size of the file it has to read. */
type Pending = { cost: number; resolve: (value: WorkerResponse) => void; reject: (error: Error) => void; onPart?: OnPart };

interface Reader {
  worker: Worker;
  pending: Map<number, Pending>;
  /** Engines it has, or is about to get. */
  engines: Set<string>;
  /** Bytes its engines held after the last file. */
  memory: number;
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
/** Engines that take a large file in pieces, if it starts like this. */
const IN_PIECES: Record<string, RegExp> = { step: /ISO-10303-21/ };
/** The others take it in one block, which can have no more bytes in WebAssembly. */
const MOST_BYTES = 2 ** 31 - 1;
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
  const reader: Reader = { worker, pending: new Map(), engines: new Set(), memory: 0 };
  worker.onmessage = ({ data: message }: MessageEvent<WorkerResponse>) => {
    const entry = reader.pending.get(message.id);
    if (message.type === 'look' || message.type === 'shares') {
      entry?.onPart?.(message);
      return;
    }
    reader.pending.delete(message.id);
    if (message.type !== 'error') entry?.resolve(message);
    else {
      entry?.reject(new Error(message.message));
      if (message.fatal) stop(reader, new Error('The 3D engine stopped and was restarted.'));
    }
    if (message.type === 'model') reader.memory = message.memory;
    if (reader.pending.size === 0 && reader.memory > MOST_IDLE_MEMORY) {
      const isLast = readers.length === 1 && readers[0] === reader;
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

function send(reader: Reader, request: Omit<WorkerRequest, 'id'>, onPart?: OnPart): Promise<WorkerResponse> {
  const { bytes } = request;
  const size = bytes instanceof Blob ? bytes.size : (bytes?.byteLength ?? 0);
  const cost = request.type === 'share' ? size * SHARE_COST : size;
  const answer = ask(reader, cost, onPart, (id) =>
    reader.worker.postMessage({ ...request, id } satisfies WorkerRequest, bytes instanceof ArrayBuffer ? [bytes] : []),
  );
  if (request.engine) equip(reader, request.engine);
  return answer;
}

function ask(reader: Reader, cost: number, onPart: OnPart | undefined, post: (id: number) => void): Promise<WorkerResponse> {
  const id = nextId++;
  clearTimeout(reader.retire);
  const answer = new Promise<WorkerResponse>((resolve, reject) =>
    reader.pending.set(id, { cost, resolve, reject, onPart }),
  );
  post(id);
  return answer;
}

/** Makes simple versions of the meshes of a block in a worker, from a copy of it. */
export async function simplifyModelBlock(block: ModelBlock, meshes: MeshRange[]): Promise<SimpleBlock> {
  const copy = { vertices: block.vertices.slice(), indices: block.indices.slice(), edges: block.edges.slice() };
  const buffers = [copy.vertices.buffer, copy.indices.buffer, copy.edges.buffer];
  const cost = buffers.reduce((sum, { byteLength }) => sum + byteLength, 0);
  const reader = pick();
  const response = await ask(reader, cost, undefined, (id) =>
    reader.worker.postMessage({ type: 'simplify', id, block: copy, meshes } satisfies SimplifyRequest, buffers),
  );
  if (response.type !== 'simple') throw new Error('Unexpected 3D engine response.');
  return response.simple;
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

/** The least busy worker besides `reader`, or a new one if all have something to do. */
function pickOther(reader: Reader): Reader {
  const others = readers.filter((other) => other !== reader);
  const least = others.reduce<Reader | null>((best, other) => (best && load(best) <= load(other) ? best : other), null);
  if (least && (load(least) === 0 || readers.length >= READERS)) return least;
  return readers.length < READERS ? start() : reader;
}

/** Sends `reader` the pieces of a file, which the other workers make compact. */
async function sendPieces(
  reader: Reader,
  engine: string,
  file: LargeFile,
  pieces: number,
  isRaw: boolean,
  onProgress?: (fraction: number) => void,
) {
  const post = (number: number, bytes: ArrayBuffer | Blob) =>
    reader.worker.postMessage(
      { type: 'piece', pieces, number, bytes, isRaw } satisfies PieceMessage,
      bytes instanceof ArrayBuffer ? [bytes] : [],
    );
  const busy = new Set<Promise<void>>();
  let count = 0;
  let done = 0;
  let isDropped = true;
  try {
    for await (const piece of file.pieces()) {
      const number = count++;
      if (isRaw) {
        post(number, piece);
        continue;
      }
      const size = piece instanceof Blob ? piece.size : piece.byteLength;
      const request = { type: 'digest', engine, fileName: '', bytes: piece, isFirst: number === 0 } as const;
      const job = send(pickOther(reader), request).then((response) => {
        if (response.type !== 'digest') throw new Error('Unexpected 3D engine response.');
        post(number, response.bytes);
        busy.delete(job);
        done += size;
        onProgress?.(Math.min(done / file.size, 1));
      });
      busy.add(job);
      // One more than there are workers, so that none waits for its next piece.
      if (busy.size > READERS) await Promise.race(busy);
    }
    await Promise.all(busy);
    isDropped = false;
  } finally {
    busy.forEach((job) => job.catch(() => undefined));
    reader.worker.postMessage({ type: 'last', pieces, isDropped } satisfies LastPieceMessage);
  }
}

async function sceneOf(answer: Promise<WorkerResponse>) {
  const response = await answer;
  if (response.type !== 'model') throw new Error('Unexpected 3D engine response.');
  return response;
}

/**
 * Read a 3D file in a worker, and a large one in several where the engine can
 * do that. A buffer is transferred. While the file is still read, `onLook` is
 * told whenever there is more to see; the function it gets gives the model so
 * far. `onProgress` is told how much of a large file is read.
 */
export async function openModel(
  { engine, exact }: ModelFormat,
  fileName: string,
  file: ArrayBuffer | LargeFile,
  onLook?: (soFar: () => ModelScene) => void,
  onProgress?: (fraction: number) => void,
) {
  const started = performance.now();
  const request: Omit<WorkerRequest, 'id'> = { type: 'open', engine, fileName, looks: onLook !== undefined };
  const size = file instanceof ArrayBuffer ? file.byteLength : file.size;
  const inPieces =
    !(file instanceof ArrayBuffer) && IN_PIECES[engine]?.test(String.fromCharCode(...new Uint8Array(file.head).subarray(0, 1024)));
  if (file instanceof ArrayBuffer) request.bytes = file;
  else if (!inPieces) {
    if (size > MOST_BYTES) {
      throw new Error(`This file has ${(size / 1e9).toFixed(1)} GB. In a browser, files of its kind can have up to 2.1 GB.`);
    }
    request.bytes = file.blob ?? (await file.whole(onProgress));
  }
  if (exact) request.exact = { engine: exact, wasmUrl: engineUrl(exact) };
  const reader = pick();
  const worth = engine in SHARED ? Math.floor(size / SHARED[engine]) : 0;
  const shares: Promise<void>[] = [];
  // The workers start, and get the engine, while this one reads.
  const others = worth > 0 ? helpersFor(engine, Math.min(worth, READERS - 1), reader) : 0;
  if (others > 0) {
    request.helpers = others;
    request.looks = true; // the shares need the nodes before the rest is done
  }
  const growing = new Growing();
  const soFar = () => growing.scene();
  const tell = () => growing.isVisible && onLook?.(soFar);
  const onPart: OnPart = (message) => {
    if (message.type === 'look') {
      growing.add(message.scene);
      tell();
      return;
    }
    for (const bytes of message.shares) {
      const share = sceneOf(send(pick(), { type: 'share', engine, fileName, bytes })).then(({ scene }) => {
        growing.addShare(scene);
        tell();
      });
      share.catch(() => undefined); // reported below
      shares.push(share);
    }
  };
  const read = async (isRaw = false) => {
    if (!inPieces) return sceneOf(send(reader, request, onPart));
    const pieces = nextId++;
    const reading = sceneOf(send(reader, { ...request, pieces }, onPart));
    reading.catch(() => undefined); // if the pieces fail, they say why
    await sendPieces(reader, engine, file as LargeFile, pieces, isRaw, onProgress);
    return reading;
  };
  const own = await read().catch((error: unknown) => {
    if (!inPieces || !(error instanceof Error) || !error.message.startsWith(ONE_BY_ONE)) throw error;
    return read(true);
  });
  if (shares.length === 0 && own.scene.info.after === undefined) return { scene: own.scene, readMs: own.readMs };
  growing.add(own.scene);
  if (shares.length > 0) tell();
  await Promise.all(shares);
  return { scene: growing.scene(), readMs: performance.now() - started };
}

/** Start a worker and load an engine, if one is given, so that a file only has to be read. */
export async function prepareModelEngine(engine?: string): Promise<void> {
  await send(pick(), { type: 'prepare', engine: engine ?? '', fileName: '' });
}
