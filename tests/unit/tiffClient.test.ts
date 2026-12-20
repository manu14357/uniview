import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { EngineRequest, EngineResponse } from '../../src/renderers/shared/engineProtocol';
import type { TiffFile } from '../../src/renderers/image/tiffClient';

const workers: FakeWorker[] = [];
/** What the next worker does with a drawing: answer, or go on for ever. */
let isStuck = false;

/** Knows the files it opened, as the engine does. */
class FakeWorker {
  onmessage: ((event: { data: EngineResponse }) => void) | null = null;
  onerror = null;
  readonly files = new Set<number>();
  /** Works on a call that never ends, so it hears nothing else. */
  private hangs = false;
  constructor() {
    workers.push(this);
  }
  terminate() {}
  postMessage(request: EngineRequest) {
    if (request.type !== 'call' || this.hangs) return;
    const [file, data] = request.args as [number, ArrayBuffer];
    const answer = (response: object) => setTimeout(() => this.onmessage?.({ data: { id: request.id, ...response } as never }));
    answer({ type: 'started' });
    if (request.method === 'open') {
      if (!data.byteLength) return answer({ type: 'error', message: 'unreachable', fatal: true });
      this.files.add(file);
      return answer({ type: 'result', value: { info: { pages: [] }, picture: {} } });
    }
    if (request.method === 'close') {
      this.files.delete(file);
      return answer({ type: 'result' });
    }
    if (isStuck) return void (this.hangs = true);
    if (!this.files.has(file)) return answer({ type: 'error', code: 'closed', message: 'This image was closed.', fatal: false });
    return answer({ type: 'result', value: { drawnOf: file } });
  }
}

let openTiff: (data: ArrayBuffer, signal?: AbortSignal) => Promise<TiffFile>;
beforeEach(async () => {
  isStuck = false;
  workers.length = 0;
  vi.resetModules();
  vi.stubGlobal('Worker', FakeWorker);
  ({ openTiff } = await import('../../src/renderers/image/tiffClient'));
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const bytes = (length = 8) => new ArrayBuffer(length);
const area = { x: 0, y: 0, width: 1, height: 1 };

describe('open TIFF files', () => {
  it('still draw after another file stopped the engine', async () => {
    const data = bytes();
    const scan = await openTiff(data);
    expect(data.byteLength).toBe(8); // kept, to open the file again
    await expect(openTiff(bytes(0))).rejects.toThrow('made the viewer stop');
    expect(await scan.draw(1, area, 1)).toBeTruthy();
    expect(workers.length).toBeGreaterThan(1);
    scan.close();
    await new Promise((resolve) => setTimeout(resolve, 5));
    expect([...workers[workers.length - 1].files]).toEqual([]);
  });

  it('go on with the next page when one never ends', async () => {
    const scan = await openTiff(bytes());
    vi.useFakeTimers();
    isStuck = true;
    const leaving = new AbortController();
    const first = scan.draw(1, area, 1, leaving.signal);
    await vi.advanceTimersByTimeAsync(10); // on its way to the worker
    leaving.abort();
    await expect(first).rejects.toThrow();
    const next = scan.draw(2, area, 1);
    await vi.advanceTimersByTimeAsync(7000);
    isStuck = false;
    await vi.advanceTimersByTimeAsync(3000);
    expect(await next).toBeTruthy();
  });

  it('are closed when nobody waits for them any more', async () => {
    const leaving = new AbortController();
    const opening = openTiff(bytes(), leaving.signal);
    leaving.abort();
    await expect(opening).rejects.toThrow();
    await new Promise((resolve) => setTimeout(resolve, 5));
    expect([...workers[0].files]).toEqual([]);
  });
});
