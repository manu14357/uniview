import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { CadDocumentHandle as Handle } from '../../src/renderers/cad/cadClient';
import type { WorkerRequest, WorkerResponse } from '../../src/renderers/cad/protocol';

type Request<T extends WorkerRequest['type']> = Extract<WorkerRequest, { type: T }>;

/** A worker that answers when the test says so. */
class FakeWorker {
  static made: FakeWorker[] = [];
  onmessage: ((event: { data: WorkerResponse }) => void) | null = null;
  onerror = null;
  isTerminated = false;
  readonly got: WorkerRequest[] = [];
  private docs = 0;

  constructor() {
    FakeWorker.made.push(this);
  }
  postMessage(message: WorkerRequest) {
    this.got.push(message);
  }
  terminate() {
    this.isTerminated = true;
  }
  say(data: WorkerResponse) {
    if (!this.isTerminated) this.onmessage?.({ data });
  }
  of<T extends WorkerRequest['type']>(type: T) {
    return this.got.filter((message): message is Request<T> => message.type === type);
  }
  opened({ id }: Request<'open'>) {
    // As in cad.worker.ts, each worker counts from 1.
    this.say({ type: 'opened', id, docId: ++this.docs, info: { layouts: [], layers: [] } as never, readMs: 1 });
  }
  drew(id: number, layout: string) {
    this.say({ type: 'scene', id, scene: { layout } as never });
  }
}

let client: typeof import('../../src/renderers/cad/cadClient');
const settled = () => vi.advanceTimersByTimeAsync(0);
const made = () => FakeWorker.made;

beforeEach(async () => {
  vi.useFakeTimers();
  vi.stubGlobal('Worker', FakeWorker);
  vi.resetModules();
  FakeWorker.made = [];
  client = await import('../../src/renderers/cad/cadClient');
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

/** Opens a drawing whose first layout is called `name`. */
async function open(name: string): Promise<Handle> {
  const opening = client.CadDocumentHandle.open(new ArrayBuffer(1), 'dwg');
  await settled();
  const worker = made().at(-1)!;
  const request = worker.of('open').at(-1)!;
  worker.opened(request);
  worker.drew(request.sceneId, name);
  return opening;
}

describe('CAD worker', () => {
  it('stays for the next drawing', async () => {
    const first = await open('a');
    expect(await first.firstScene).toEqual({ layout: 'a' });
    first.close();
    await open('b');
    expect(made()).toHaveLength(1);
    expect(made()[0].of('close')).toEqual([{ type: 'close', docId: 1 }]);
  });

  it('is replaced when it goes on with a closed drawing', async () => {
    const read = client.startCadRead(new ArrayBuffer(1), 'dxf')!;
    await settled();
    client.dropCadRead(read);
    await expect(read.opening).rejects.toMatchObject({ name: 'AbortError' });
    const next = client.CadDocumentHandle.open(new ArrayBuffer(1), 'dwg');
    await settled();
    expect(made()[0].of('open')).toHaveLength(1); // the next one waits a moment
    await vi.advanceTimersByTimeAsync(client.GRACE_MS);
    expect(made().map((worker) => worker.isTerminated)).toEqual([true, false]);
    made()[1].opened(made()[1].of('open')[0]);
    await expect(next).resolves.toBeDefined();
  });

  it('is kept when the closed drawing is read soon, and that drawing is closed', async () => {
    const read = client.startCadRead(new ArrayBuffer(1), 'dwg')!;
    await settled();
    client.dropCadRead(read);
    const [worker] = made();
    const [request] = worker.of('open');
    worker.opened(request);
    worker.drew(request.sceneId, 'a');
    expect(worker.of('close')).toEqual([{ type: 'close', docId: 1 }]);
    await open('b');
    await vi.advanceTimersByTimeAsync(client.GRACE_MS * 2);
    expect(made()).toHaveLength(1);
    expect(worker.isTerminated).toBe(false);
  });

  it('stays for another drawing that is open in it, and ends with that one', async () => {
    const shown = await open('shown');
    const read = client.startCadRead(new ArrayBuffer(1), 'dxf')!;
    await settled();
    client.dropCadRead(read);
    await vi.advanceTimersByTimeAsync(client.GRACE_MS);
    await open('next');
    expect(made().map((worker) => worker.isTerminated)).toEqual([false, false]);
    const layout = shown.compile('Layout1');
    made()[0].drew(made()[0].of('compile')[0].id, 'Layout1');
    expect(await layout).toEqual({ layout: 'Layout1' });
    shown.close();
    expect(made().map((worker) => worker.isTerminated)).toEqual([true, false]);
  });

  it('is replaced when a layout is built for a closed drawing', async () => {
    const drawing = await open('a');
    const layout = drawing.compile('huge');
    drawing.close();
    await expect(layout).rejects.toMatchObject({ name: 'AbortError' });
    await vi.advanceTimersByTimeAsync(client.GRACE_MS);
    expect(made()[0].isTerminated).toBe(true);
  });

  it('does not mix up drawings after the engine crashed', async () => {
    const shown = await open('shown');
    const crashing = client.CadDocumentHandle.open(new ArrayBuffer(1), 'dwg');
    await settled();
    const [first] = made();
    first.say({ type: 'error', id: first.of('open')[1].id, message: 'unreachable', fatal: true });
    await expect(crashing).rejects.toThrow('unreachable');
    expect(first.isTerminated).toBe(true);

    const other = await open('other'); // number 1 in its worker, as `shown` was in the first
    expect([shown.isGone, other.isGone]).toEqual([true, false]);
    await expect(shown.compile('Layout1')).rejects.toThrow('restarted');
    shown.close();
    expect(made()[1].got.map(({ type }) => type)).toEqual(['open']);
  });

  it('does not read a drawing that was closed before its turn', async () => {
    const controller = new AbortController();
    const opening = client.CadDocumentHandle.open(new ArrayBuffer(1), 'dwg', controller.signal);
    opening.catch(() => undefined);
    await settled();
    const waiting = new AbortController();
    controller.abort();
    const second = client.CadDocumentHandle.open(new ArrayBuffer(1), 'dwg', waiting.signal);
    waiting.abort();
    const refused = expect(second).rejects.toMatchObject({ name: 'AbortError' });
    await vi.advanceTimersByTimeAsync(client.GRACE_MS);
    await refused;
    expect(made().flatMap((worker) => worker.of('open'))).toHaveLength(1);
  });
});
