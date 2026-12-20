import type { EngineApi, EngineRequest, EngineResponse } from './engineProtocol';

/**
 * An engine refused a file. `code` is the engine's own, such as `password`, or
 * `stopped` for the call that stopped the engine itself.
 */
export class EngineError extends Error {
  constructor(
    message: string,
    readonly code?: string,
    /** The worker was replaced: documents opened before are gone. */
    readonly restarted = false,
  ) {
    super(message);
    this.name = 'EngineError';
  }
}

interface Pending {
  resolve: (value: unknown) => void;
  reject: (error: Error) => void;
}

export interface CallOptions {
  transfer?: Transferable[];
  signal?: AbortSignal;
  /** Calls with a higher priority overtake waiting ones. Default 0. */
  priority?: number;
}

/** How long a call may go on after it was given up before its worker is replaced. */
export const STUCK_MS = 8000;

/**
 * Calls an engine in a worker. The worker is started once and stays for the
 * next file, so only the first file pays for loading the engine.
 */
export class EngineHost<Api extends EngineApi> {
  private worker: Worker | null = null;
  private readonly pending = new Map<number, Pending>();
  /** Calls given up that the worker may still be busy with. */
  private readonly abandoned = new Map<number, ReturnType<typeof setTimeout>>();
  private nextId = 1;

  constructor(
    /** Must contain the literal `new Worker(new URL('./x.worker.ts', import.meta.url), ...)`. */
    private readonly create: () => Worker,
    private readonly wasmUrl: () => string,
  ) {}

  /** Start the worker and load the engine, so that a file only has to be read. */
  prepare(): void {
    if (typeof Worker === 'undefined') return; // server rendering
    this.post({ type: 'prepare', wasmUrl: this.wasmUrl() });
  }

  call<M extends keyof Api & string>(
    method: M,
    args: Parameters<Api[M]>,
    { transfer = [], signal, priority = 0 }: CallOptions = {},
  ): Promise<Awaited<ReturnType<Api[M]>>> {
    if (signal?.aborted) return Promise.reject(aborted());
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      const onAbort = () => {
        if (!this.pending.delete(id)) return;
        this.abandoned.set(
          id,
          setTimeout(() => this.restart('The engine was busy with a closed file and was restarted.'), STUCK_MS),
        );
        this.worker?.postMessage({ type: 'cancel', id } satisfies EngineRequest);
        reject(aborted());
      };
      const done = () => signal?.removeEventListener('abort', onAbort);
      this.pending.set(id, {
        resolve: (value) => {
          done();
          resolve(value as Awaited<ReturnType<Api[M]>>);
        },
        reject: (error) => {
          done();
          reject(error);
        },
      });
      signal?.addEventListener('abort', onAbort, { once: true });
      try {
        this.post({ type: 'call', id, method, args, priority, wasmUrl: this.wasmUrl() }, transfer);
      } catch (error) {
        this.pending.delete(id);
        done();
        reject(error instanceof Error ? error : new Error(String(error)));
      }
    });
  }

  private post(message: EngineRequest, transfer: Transferable[] = []) {
    this.worker ??= this.start();
    this.worker.postMessage(message, transfer);
  }

  private start(): Worker {
    const worker = this.create();
    worker.onmessage = (event: MessageEvent<EngineResponse>) => {
      if (worker !== this.worker) return;
      const message = event.data;
      clearTimeout(this.abandoned.get(message.id));
      this.abandoned.delete(message.id);
      const entry = this.pending.get(message.id);
      this.pending.delete(message.id);
      if (message.type === 'result') {
        entry?.resolve(message.value);
        return;
      }
      entry?.reject(new EngineError(message.message, message.fatal ? 'stopped' : message.code, message.fatal));
      if (message.fatal) this.restart('The engine stopped and was restarted.');
    };
    worker.onerror = (event) => {
      event.preventDefault();
      if (worker === this.worker) this.restart(event.message || 'The engine failed to start.');
    };
    return worker;
  }

  /** Replace the worker; every open call fails. */
  private restart(reason: string) {
    this.worker?.terminate();
    this.worker = null;
    for (const timer of this.abandoned.values()) clearTimeout(timer);
    this.abandoned.clear();
    const waiting = [...this.pending.values()];
    this.pending.clear();
    for (const entry of waiting) entry.reject(new EngineError(reason, undefined, true));
  }
}

function aborted(): Error {
  return new DOMException('The call was given up.', 'AbortError');
}
