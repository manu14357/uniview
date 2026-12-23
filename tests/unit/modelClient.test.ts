import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ModelFormat } from '../../src/renderers/model/shared/format';
import type { WorkerRequest, WorkerResponse } from '../../src/renderers/model/shared/protocol';

/** A worker that answers when the test says so. */
class FakeWorker {
  static made: FakeWorker[] = [];
  onmessage: ((event: { data: WorkerResponse }) => void) | null = null;
  onerror = null;
  isTerminated = false;
  readonly opens: WorkerRequest[] = [];

  constructor() {
    FakeWorker.made.push(this);
  }
  postMessage(message: WorkerRequest) {
    if (message.type === 'open') this.opens.push(message);
  }
  terminate() {
    this.isTerminated = true;
  }
  answer(number = 0) {
    const scene = { info: { meshes: [], nodes: [] }, blocks: [] } as never;
    this.onmessage?.({ data: { type: 'model', id: this.opens[number].id, scene, readMs: 1, memory: 0 } });
  }
}

const FORMAT = { engine: 'creo', extensions: {} } as ModelFormat;
let client: typeof import('../../src/renderers/model/shared/modelClient');
const made = () => FakeWorker.made;
const open = (signal?: AbortSignal, size = 10) =>
  client.openModel(FORMAT, 'a.prt', new ArrayBuffer(size), undefined, undefined, signal);

beforeEach(async () => {
  vi.useFakeTimers();
  vi.stubGlobal('Worker', FakeWorker);
  vi.stubGlobal('fetch', () => new Promise(() => undefined)); // the engine is not needed here
  vi.stubGlobal('navigator', { hardwareConcurrency: 3 }); // two workers
  vi.resetModules();
  FakeWorker.made = [];
  client = await import('../../src/renderers/model/shared/modelClient');
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('3D workers', () => {
  it('stop when they go on with a closed model, which the next one does not wait for', async () => {
    const closed = new AbortController();
    const first = open(closed.signal);
    closed.abort();
    await expect(first).rejects.toMatchObject({ name: 'AbortError' });
    const second = open();
    expect(made()[1].opens).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(client.GRACE_MS);
    expect(made().map((worker) => worker.isTerminated)).toEqual([true, false]);
    made()[1].answer();
    await expect(second).resolves.toMatchObject({ readMs: 1 });
  });

  it('stay when they are done with a closed model soon', async () => {
    const closed = new AbortController();
    const first = open(closed.signal);
    closed.abort();
    await expect(first).rejects.toMatchObject({ name: 'AbortError' });
    made()[0].answer();
    await vi.advanceTimersByTimeAsync(client.GRACE_MS);
    void open();
    expect(made()).toHaveLength(1);
    expect(made()[0].isTerminated).toBe(false);
  });

  it('stay for a model that somebody still waits for, and stop after it', async () => {
    const closed = new AbortController();
    const shown = open();
    const first = open(closed.signal);
    closed.abort();
    await expect(first).rejects.toMatchObject({ name: 'AbortError' });
    await vi.advanceTimersByTimeAsync(client.GRACE_MS);
    expect(made()[0].isTerminated).toBe(false);
    made()[0].answer();
    await expect(shown).resolves.toBeDefined();
    await vi.advanceTimersByTimeAsync(client.GRACE_MS);
    expect(made()[0].isTerminated).toBe(true);
  });

  it('are free for the next model when all of them were busy with a closed assembly', async () => {
    const closed = new AbortController();
    const parts = Array.from({ length: 4 }, () => open(closed.signal, 4e6));
    expect(made()).toHaveLength(2);
    closed.abort();
    await Promise.allSettled(parts);
    void open();
    expect(made().map((worker) => worker.isTerminated)).toEqual([true, true, false]);
    expect(made()[2].opens).toHaveLength(1);
  });

  it('do not start for a model that is closed already', async () => {
    const closed = AbortSignal.abort();
    await expect(open(closed)).rejects.toMatchObject({ name: 'AbortError' });
    expect(made()).toHaveLength(0);
  });
});
