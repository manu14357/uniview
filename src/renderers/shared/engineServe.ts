/// <reference lib="webworker" />
import type { EngineApi, EngineRequest, EngineResponse } from './engineProtocol';

/** The parts of the worker's global scope that are used; a test gives its own. */
export interface EngineScope {
  postMessage(message: EngineResponse, transfer: Transferable[]): void;
  onmessage: ((event: MessageEvent<EngineRequest>) => void) | null;
}

export interface EngineSetup<Api extends EngineApi> {
  /** wasm-bindgen's `init`. */
  load: (wasmUrl: string) => Promise<unknown>;
  methods: Api;
  /**
   * Runs the engine on a small built-in file. Browsers optimise a function
   * after it has run for a while, so it runs `warmUpRuns` times (default 16).
   */
  warmUp?: (run: number) => void;
  warmUpRuns?: number;
}

const TRANSFER = Symbol('transfer');

/** Let a method's result move its buffers to the page instead of copying them. */
export function moving<T extends object>(value: T, transfer: Transferable[]): T {
  Object.defineProperty(value, TRANSFER, { value: transfer });
  return value;
}

/** An error of the engine: wasm-bindgen throws what Rust returned, a string or an `Error`. */
function describe(error: unknown): { message: string; code?: string } {
  const message = error instanceof Error ? error.message : typeof error === 'string' ? error : 'Unknown engine error';
  // Engines mark refusals the viewer treats specially: "[password] This file is protected."
  const marked = /^\[([a-z-]+)\] ([\s\S]*)$/.exec(message);
  return marked ? { code: marked[1], message: marked[2] } : { message };
}

/** A trap: the engine's memory can no longer be trusted. */
function isFatal(error: unknown): boolean {
  if (typeof WebAssembly === 'undefined') return false;
  return error instanceof WebAssembly.RuntimeError || error instanceof RangeError;
}

/** Answer the calls of an {@link EngineHost} in this worker. */
export function serveEngine<Api extends EngineApi>(
  { load, methods, warmUp, warmUpRuns = 16 }: EngineSetup<Api>,
  scope: EngineScope = self as unknown as EngineScope,
): void {
  type Call = Extract<EngineRequest, { type: 'call' }>;
  const queue: Call[] = [];
  let ready: Promise<unknown> | null = null;
  let busy = false;
  let warmUps = 0;
  let calls = 0;

  const tryToLoad = async (wasmUrl: string) => {
    // Some browsers switch it off in their strictest mode.
    if (typeof WebAssembly === 'undefined') throw new Error('This browser does not allow WebAssembly, which is needed to show this file.');
    try {
      // Twice, as a download can break off.
      await load(wasmUrl).catch(() => load(wasmUrl));
    } catch (error) {
      if (/unsafe-eval|Content.Security.Policy|\bCSP\b/i.test(describe(error).message)) {
        throw new Error("The security rules of this site (Content-Security-Policy) do not allow WebAssembly: script-src needs 'wasm-unsafe-eval'.");
      }
      throw new Error(`A part of the viewer could not be loaded. Check the connection, then open the file again. (${describe(error).message})`);
    }
  };
  const loaded = (wasmUrl: string) =>
    (ready ??= tryToLoad(wasmUrl).catch((error: unknown) => {
      ready = null; // a later file may find the network back
      throw error;
    }));

  /** One run per task, so a file that arrives in between is served next. */
  const keepWarmingUp = () => {
    if (!warmUp || calls > 0 || warmUps >= warmUpRuns) return;
    try {
      warmUp(warmUps++);
    } catch {
      return; // shows when a file is opened
    }
    setTimeout(keepWarmingUp, 0);
  };

  const run = async (call: Call) => {
    try {
      await loaded(call.wasmUrl);
      const method = Object.hasOwn(methods, call.method) ? methods[call.method] : undefined;
      if (!method) throw new Error(`The engine has no method "${call.method}".`);
      scope.postMessage({ type: 'started', id: call.id }, []);
      const value: unknown = await method(...call.args);
      const transfer = (value as { [TRANSFER]?: Transferable[] } | null | undefined)?.[TRANSFER] ?? [];
      scope.postMessage({ type: 'result', id: call.id, value }, transfer);
    } catch (error) {
      scope.postMessage({ type: 'error', id: call.id, ...describe(error), fatal: isFatal(error) }, []);
    }
  };

  const pump = async () => {
    if (busy) return;
    busy = true;
    while (queue.length) {
      let next = 0;
      for (let i = 1; i < queue.length; i++) if (queue[i].priority > queue[next].priority) next = i;
      await run(queue.splice(next, 1)[0]);
      // Let messages in: one may cancel or overtake the waiting calls.
      if (queue.length) await task();
    }
    busy = false;
  };

  scope.onmessage = ({ data: message }) => {
    if (message.type === 'prepare') {
      // A failure shows when a file is opened, which tries again.
      loaded(message.wasmUrl).then(keepWarmingUp, () => undefined);
    } else if (message.type === 'cancel') {
      const at = queue.findIndex((call) => call.id === message.id);
      if (at < 0) return; // done, or running: its answer is dropped by the page
      queue.splice(at, 1);
      scope.postMessage({ type: 'error', id: message.id, message: 'Cancelled.', fatal: false }, []);
    } else {
      calls++;
      queue.push(message);
      void pump();
    }
  };
}

const channel = new MessageChannel();
const waiting: (() => void)[] = [];
channel.port1.onmessage = () => waiting.shift()?.();

/** The next task, without the 4 ms that nested timers wait. */
function task(): Promise<void> {
  return new Promise((resolve) => {
    waiting.push(resolve);
    channel.port2.postMessage(0);
  });
}
