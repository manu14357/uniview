import { afterEach, describe, expect, it, vi } from 'vitest';
import { EngineError, EngineHost, STUCK_MS } from '../../src/renderers/shared/engineHost';
import type { EngineRequest } from '../../src/renderers/shared/engineProtocol';
import { moving, serveEngine, type EngineScope, type EngineSetup } from '../../src/renderers/shared/engineServe';

/** A worker whose messages take a task to arrive, as in a browser. */
function fakeWorkers(setup: EngineSetup<Record<string, (...args: never[]) => unknown>>) {
  const made: { terminated: boolean }[] = [];
  const create = () => {
    const worker = {
      terminated: false,
      onmessage: null as ((event: { data: unknown }) => void) | null,
      onerror: null,
      postMessage: (data: EngineRequest) => setTimeout(() => !worker.terminated && scope.onmessage?.({ data } as MessageEvent)),
      terminate: () => void (worker.terminated = true),
    };
    const scope: EngineScope = {
      onmessage: null,
      postMessage: (data) => setTimeout(() => !worker.terminated && worker.onmessage?.({ data })),
    };
    serveEngine(setup, scope);
    made.push(worker);
    return worker as unknown as Worker;
  };
  return { made, host: new EngineHost<Record<string, (...args: unknown[]) => unknown>>(create, () => 'x.wasm') };
}

const load = () => Promise.resolve();
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('engine host', () => {
  it('answers calls and keeps one worker', async () => {
    const { host, made } = fakeWorkers({ load, methods: { add: (a: number, b: number) => a + b } as never });
    expect(await Promise.all([host.call('add', [1, 2]), host.call('add', [3, 4])])).toEqual([3, 7]);
    expect(made).toHaveLength(1);
  });

  it('reports what an engine refuses, with its code, and goes on', async () => {
    const methods = {
      open: () => {
        throw '[password] This file is protected.';
      },
      ok: () => 1,
      __proto__: null,
    };
    const { host, made } = fakeWorkers({ load, methods: { ...methods } as never });
    await expect(host.call('open', [])).rejects.toMatchObject({
      code: 'password',
      message: 'This file is protected.',
      restarted: false,
    });
    await expect(host.call('toString', [])).rejects.toThrow('no method');
    expect(await host.call('ok', [])).toBe(1);
    expect(made).toHaveLength(1);
  });

  it('replaces a worker whose engine trapped', async () => {
    let trap = true;
    const methods = {
      run: () => {
        if (trap) throw new WebAssembly.RuntimeError('unreachable');
        return 'fine';
      },
    };
    const { host, made } = fakeWorkers({ load, methods: methods as never });
    const second = host.call('run', []).catch((e: unknown) => e);
    const both = await Promise.all([second, host.call('run', []).catch((e: unknown) => e)]);
    for (const error of both) expect(error).toBeInstanceOf(EngineError);
    expect((both[0] as EngineError).restarted).toBe(true);
    trap = false;
    expect(await host.call('run', [])).toBe('fine');
    expect(made.map((w) => w.terminated)).toEqual([true, false]);
  });

  it('serves urgent calls first and drops cancelled ones', async () => {
    const order: string[] = [];
    const methods = { draw: (name: string) => new Promise<void>((r) => setTimeout(() => (order.push(name), r()), 20)) };
    const { host } = fakeWorkers({ load, methods: methods as never });
    const gone = new AbortController();
    const calls = [
      host.call('draw', ['first']),
      host.call('draw', ['later']),
      host.call('draw', ['dropped'], { signal: gone.signal }).catch((e: Error) => order.push(e.name)),
      host.call('draw', ['urgent'], { priority: 1 }),
    ];
    await new Promise((r) => setTimeout(r, 5));
    gone.abort();
    await Promise.all(calls);
    expect(order).toEqual(['AbortError', 'first', 'urgent', 'later']);
    await expect(host.call('draw', ['x'], { signal: gone.signal })).rejects.toMatchObject({ name: 'AbortError' });
  });

  it('replaces a worker that does not finish a call nobody waits for', async () => {
    vi.useFakeTimers();
    const { host, made } = fakeWorkers({ load, methods: { hang: () => new Promise(() => undefined) } as never });
    const gone = new AbortController();
    const call = host.call('hang', [], { signal: gone.signal }).catch((e: Error) => e.name);
    await vi.advanceTimersByTimeAsync(10);
    gone.abort();
    expect(await call).toBe('AbortError');
    await vi.advanceTimersByTimeAsync(STUCK_MS + 10);
    expect(made[0].terminated).toBe(true);
  });

  it('does not replace a worker that is busy with a call somebody waits for, or still loads', async () => {
    vi.useFakeTimers();
    const slowly = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));
    const { host, made } = fakeWorkers({ load: () => slowly(STUCK_MS * 2), methods: { draw: () => slowly(STUCK_MS * 2) } as never });
    const gone = new AbortController();
    const wanted = host.call('draw', []);
    host.call('draw', [], { signal: gone.signal }).catch(() => undefined);
    await vi.advanceTimersByTimeAsync(10);
    gone.abort();
    await vi.advanceTimersByTimeAsync(STUCK_MS * 5);
    await wanted;
    expect(made.map((w) => w.terminated)).toEqual([false]);
  });

  it('says in plain words that a file stopped the engine, or that the browser has none', async () => {
    const trap = () => {
      throw new WebAssembly.RuntimeError('unreachable');
    };
    const { host } = fakeWorkers({ load, methods: { trap } as never });
    await expect(host.call('trap', [])).rejects.toMatchObject({ message: expect.stringMatching(/damaged, or too large/), cause: 'unreachable' });
    vi.stubGlobal('WebAssembly', undefined);
    await expect(host.call('trap', [])).rejects.toThrow('does not allow WebAssembly');
    await expect(host.call('trap', [])).rejects.toThrow('does not allow WebAssembly');
  });

  it('names the security rule that keeps the engine from starting', async () => {
    const refused = "WebAssembly.instantiateStreaming(): Refused to compile or instantiate WebAssembly module because 'unsafe-eval' is not an allowed source of script";
    const { host } = fakeWorkers({ load: () => Promise.reject(new Error(refused)), methods: { ok: () => 1 } as never });
    await expect(host.call('ok', [])).rejects.toThrow(/script-src needs 'wasm-unsafe-eval'/);
  });

  it('tries to load the engine again after a failure', async () => {
    let online = false;
    const { host } = fakeWorkers({
      load: () => (online ? Promise.resolve() : Promise.reject(new Error('offline'))),
      methods: { ok: () => 1 } as never,
    });
    await expect(host.call('ok', [])).rejects.toThrow('offline');
    online = true;
    expect(await host.call('ok', [])).toBe(1);
  });

  it('goes on when only the first download of the engine breaks off', async () => {
    const load = vi.fn(() => Promise.resolve()).mockRejectedValueOnce(new Error('Response body loading was aborted'));
    const { host } = fakeWorkers({ load, methods: { ok: () => 1 } as never });
    expect(await host.call('ok', [])).toBe(1);
    expect(load).toHaveBeenCalledTimes(2);
  });

  it('warms up only until the first file', async () => {
    vi.stubGlobal('Worker', class {});
    let runs = 0;
    const { host } = fakeWorkers({ load, methods: { ok: () => 1 } as never, warmUp: () => void runs++, warmUpRuns: 4 });
    host.prepare();
    await vi.waitFor(() => expect(runs).toBe(4));
    await host.call('ok', []);
    expect(runs).toBe(4);
  });

  it('moves buffers it is told to move', async () => {
    const buffer = new ArrayBuffer(4);
    let moved: Transferable[] = [];
    const scope: EngineScope = { onmessage: null, postMessage: (_, transfer) => void (moved = transfer) };
    serveEngine({ load, methods: { get: () => moving({ buffer }, [buffer]) } }, scope);
    scope.onmessage?.({ data: { type: 'call', id: 1, method: 'get', args: [], priority: 0, wasmUrl: '' } } as never);
    await vi.waitFor(() => expect(moved).toEqual([buffer]));
  });
});
