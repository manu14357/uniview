/// <reference lib="webworker" />
import { ENGINES, type Engine } from '../engines';
import {
  NEEDS_EXACT,
  type EngineMessage,
  type LastPieceMessage,
  type ModelBlock,
  type ModelInfo,
  type ModelScene,
  type PieceMessage,
  type SimplifyRequest,
  type WorkerRequest,
  type WorkerResponse,
} from './protocol';
import { simplifyBlock } from './simplify';

declare const self: DedicatedWorkerGlobalScope;

const ready = new Map<string, Promise<Engine>>();
/** Sent by the page. Kept: it sends each once, which can be before a file needs it. */
const modules = new Map<string, WebAssembly.Module>();
/** Asked for before the page has sent them. */
const expected = new Map<string, (message: EngineMessage) => void>();
const warm = new Set<string>();
const memories: WebAssembly.Memory[] = [];

function post(message: WorkerResponse, transfer: Transferable[] = []) {
  self.postMessage(message, transfer);
}

/** The module that the page has sent, or is about to send. */
function moduleOf(name: string): Promise<WebAssembly.Module> {
  const module = modules.get(name);
  if (module) return Promise.resolve(module);
  return new Promise((resolve, reject) =>
    expected.set(name, ({ module, error }) => (module ? resolve(module) : reject(new Error(error)))),
  );
}

/** The engine, from `wasmUrl` or else from the module that the page sends. */
function load(name: string, wasmUrl?: string): Promise<Engine> {
  let engine = ready.get(name);
  if (!engine) {
    const source = wasmUrl ? Promise.resolve(wasmUrl) : moduleOf(name);
    engine = Promise.all([ENGINES[name](), source]).then(async ([loaded, module_or_path]) => {
      memories.push((await loaded.default({ module_or_path })).memory);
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

const bytesOf = async (file: ArrayBuffer | Blob) => new Uint8Array(file instanceof Blob ? await file.arrayBuffer() : file);

/** Pieces of files that are being opened, in the order in which they came. */
const inbox = new Map<number, (PieceMessage | LastPieceMessage)[]>();
/** Called when there is more in the inbox. */
const waiting = new Map<number, () => void>();

/** All pieces of a file, as soon as the last one is here. */
async function collect({ Pieces }: Engine, number: number) {
  const pieces = new Pieces!();
  try {
    for (;;) {
      const message = inbox.get(number)?.shift();
      if (!message) {
        await new Promise<void>((resolve) => waiting.set(number, resolve));
      } else if (message.type === 'last') {
        if (message.isDropped) throw new Error('The rest of the file did not come.');
        return pieces;
      } else {
        const bytes = await bytesOf(message.bytes);
        if (message.isRaw) pieces.addNext(bytes);
        else pieces.add(message.number, bytes);
      }
    }
  } catch (error) {
    pieces.free();
    throw error;
  } finally {
    inbox.delete(number);
    waiting.delete(number);
  }
}

/** Opens a file; large ones in two steps, so that other workers can draw a part of it. */
async function open(engine: Engine, message: WorkerRequest) {
  const { id, helpers, bytes, pieces } = message;
  let file;
  if (pieces !== undefined) {
    const all = await collect(engine, pieces);
    setLooks(engine, message);
    file = all.begin();
    all.free();
  } else {
    const whole = await bytesOf(bytes!);
    setLooks(engine, message);
    if (!helpers || !engine.begin) return engine.open(whole);
    file = engine.begin(whole);
  }
  // Each at once: the others begin while the next one is made.
  file.shareOut(helpers ?? 0, ({ buffer }) => post({ type: 'share', id, share: buffer as ArrayBuffer }, [buffer]));
  return file.finish();
}

function sceneOf(model: ReturnType<Engine['open']>): ModelScene {
  const info = JSON.parse(model.info()) as ModelInfo;
  const arrays = model.takeBlocks();
  const blocks: ModelBlock[] = [];
  for (let i = 0; i < arrays.length; i += 3) {
    blocks.push({ vertices: arrays[i], indices: arrays[i + 1], edges: arrays[i + 2] });
  }
  const scene = { info, blocks, matrices: model.takeMatrices(), links: model.takeLinks() } as ModelScene;
  model.free();
  return scene;
}

/** The memory of a scene, which then moves to the page without a copy. */
function buffersOf({ blocks, matrices, links }: ModelScene): Transferable[] {
  const arrays = [matrices, links, ...blocks.flatMap(({ vertices, indices, edges }) => [vertices, indices, edges])];
  return arrays.map(({ buffer }) => buffer);
}

/** Posts what there is of the model while the engine reads on. */
function setLooks(engine: Engine, { id, looks }: WorkerRequest) {
  const look = (part: ReturnType<Engine['open']>) => {
    const scene = sceneOf(part);
    post({ type: 'look', id, scene }, buffersOf(scene));
  };
  engine.onLook(looks ? look : undefined);
}

async function read(message: WorkerRequest): Promise<ModelScene> {
  let engine = await load(message.engine);
  let model;
  if (message.type === 'share') {
    const bytes = await bytesOf(message.bytes!);
    setLooks(engine, message);
    model = engine.openShare!(bytes);
  } else {
    try {
      model = await open(engine, message);
      warm.add(message.engine);
    } catch (error) {
      const text = textOf(error);
      if (!text.startsWith(NEEDS_EXACT)) throw error;
      const reason = new Error(text.slice(NEEDS_EXACT.length).trim());
      if (!message.exact) throw reason;
      const whole = await bytesOf(message.bytes!);
      const bytes = engine.exactPart ? engine.exactPart(whole) : whole;
      engine = await load(message.exact.engine, message.exact.wasmUrl);
      setLooks(engine, message);
      try {
        model = engine.open(bytes);
      } catch (error) {
        throw error instanceof WebAssembly.RuntimeError ? error : reason;
      }
    }
  }
  return sceneOf(model);
}

type Message = WorkerRequest | SimplifyRequest | EngineMessage | PieceMessage | LastPieceMessage;

self.onmessage = async ({ data: message }: MessageEvent<Message>) => {
  if (message.type === 'piece' || message.type === 'last') {
    // After an error nobody waits for the others, which would only use up memory.
    inbox.get(message.pieces)?.push(message);
    waiting.get(message.pieces)?.();
    return;
  }
  if (message.type === 'engine') {
    if (message.module) modules.set(message.engine, message.module);
    expected.get(message.engine)?.(message);
    expected.delete(message.engine);
    return;
  }
  const { id } = message;
  if (message.type === 'open' && message.pieces !== undefined) inbox.set(message.pieces, []);
  try {
    if (message.type === 'simplify') {
      const simple = simplifyBlock(message.block, message.meshes);
      post({ type: 'simple', id, simple }, [simple.indices.buffer, simple.edges.buffer]);
      return;
    }
    if (message.type === 'prepare') {
      if (message.engine) warmUp(message.engine, await load(message.engine));
      post({ type: 'ready', id });
      return;
    }
    if (message.type === 'digest' || message.type === 'outline') {
      const { digest, outline } = await load(message.engine);
      const bytes = await bytesOf(message.bytes!);
      const { buffer } = message.type === 'outline' ? outline!(bytes, message.most ?? 0) : digest!(bytes, message.isFirst ?? false);
      post({ type: 'digest', id, bytes: buffer as ArrayBuffer }, [buffer]);
      return;
    }
    const started = performance.now();
    const scene = await read(message);
    const readMs = performance.now() - started;
    const memory = memories.reduce((sum, { buffer }) => sum + buffer.byteLength, 0);
    post({ type: 'model', id, scene, readMs, memory }, buffersOf(scene));
  } catch (error) {
    // A trap (panic, out of memory) leaves the wasm instance unusable.
    const fatal = error instanceof WebAssembly.RuntimeError;
    const text = fatal ? 'The 3D engine stopped while reading this file.' : textOf(error);
    post({ type: 'error', id, message: text, fatal });
  }
};
