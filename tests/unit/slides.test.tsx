// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { StrictMode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ControlsContext, createControlsStore } from '../../src/core/controls';
import type { EngineRequest, EngineResponse } from '../../src/renderers/shared/engineProtocol';
import { dropSlidesRead, startSlidesRead, takeSlidesRead } from '../../src/renderers/slides/preload';
import { SlidesFile } from '../../src/renderers/slides/slidesClient';
import SlidesRenderer from '../../src/renderers/slides/SlidesRenderer';

/** A worker that answers like the engine, for files whose first byte says what they are, and the second who they are. */
const PROTECTED = 1;
const DAMAGED = 2;
const ENDLESS = 3;
let opened: number[] = [];
let closed: number[] = [];
let asked: string[] = [];
let trapNext = false;
const workers: FakeWorker[] = [];

/** An empty display list. */
const EMPTY = { words: new Uint32Array([0x5556_4c01, 4, 4, 0]), text: '' };

class FakeWorker {
  onmessage: ((event: { data: EngineResponse }) => void) | null = null;
  onerror = null;
  private readonly documents = new Map<number, number>();
  terminated = false;
  constructor() {
    workers.push(this);
  }
  terminate() {
    this.terminated = true;
  }
  postMessage(request: EngineRequest) {
    if (request.type !== 'call') return;
    const answer = (response: object) => setTimeout(() => this.onmessage?.({ data: { id: request.id, ...response } as never }));
    const refuse = (code: string | undefined, message: string, fatal = false) => answer({ type: 'error', code, message, fatal });
    const [id, data, password] = request.args as [number, ArrayBuffer, string];
    asked.push(request.method);
    if (trapNext && request.method !== 'close') {
      trapNext = false;
      return refuse(undefined, 'unreachable', true);
    }
    if (request.method === 'open') {
      const [kind, name = 0] = new Uint8Array(data);
      if (kind === ENDLESS) return answer({ type: 'started' });
      if (kind === DAMAGED) return refuse('damaged', 'This presentation is damaged.');
      if (kind === PROTECTED && password !== 'right') return refuse('password', 'This file is protected.');
      opened.push(id);
      this.documents.set(id, name);
      return answer({ type: 'result', value: { slides: 3, width: 960, height: 540, title: 'A title', author: 'A. Uthor' } });
    }
    if (request.method === 'close') {
      if (this.documents.delete(id)) closed.push(id);
      return answer({ type: 'result' });
    }
    if (!this.documents.has(id)) return refuse('closed', 'The presentation was closed.');
    return answer({ type: 'result', value: request.method === 'slide' ? EMPTY : request.method === 'notes' ? `Notes of file ${this.documents.get(id)}.` : null });
  }
}

const settle = async () => {
  for (let i = 0; i < 12; i++) await act(() => new Promise((resolve) => setTimeout(resolve, 5)));
};
const file = (kind = 0, name = 0) => new Uint8Array([kind, name]).buffer;

function show(data: ArrayBuffer, strict = false) {
  const onReady = vi.fn();
  const onFail = vi.fn();
  const store = createControlsStore();
  const element = (bytes: ArrayBuffer) => {
    const view = (
      <ControlsContext.Provider value={store}>
        <SlidesRenderer data={bytes} fileName="a.ppsx" format="ppsx" theme="light" initialPage={1} onReady={onReady} onFail={onFail} />
      </ControlsContext.Provider>
    );
    return strict ? <StrictMode>{view}</StrictMode> : view;
  };
  const view = render(element(data));
  return { ...view, store, onReady, onFail, update: (bytes: ArrayBuffer) => view.rerender(element(bytes)) };
}

beforeEach(() => {
  opened = [];
  closed = [];
  asked = [];
  trapNext = false;
  vi.stubGlobal('Worker', FakeWorker);
  vi.stubGlobal(
    'ResizeObserver',
    class {
      observe() {}
      disconnect() {}
    },
  );
  vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(1000);
  vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(700);
  const context = new Proxy({} as Record<string, unknown>, {
    get: (known, key: string) => (key === 'getTransform' ? () => ({ a: 1, b: 0, c: 0, d: 1, e: 0, f: 0 }) : (known[key] ?? (() => undefined))),
    set: () => true,
  });
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(context as never);
});
afterEach(async () => {
  cleanup();
  await settle();
  vi.restoreAllMocks();
});

describe('slides viewer', () => {
  it('shows the slides and says so once', async () => {
    const { container, store, onReady, onFail, unmount } = show(file());
    expect(screen.getByText(/Opening presentation/)).toBeTruthy();
    await settle();
    expect(screen.getByRole('group', { name: 'Slide 1' }) ?? container.querySelector('.uv-page')).toBeTruthy();
    expect(store.get()).toMatchObject({ page: 1, pageCount: 3 });
    expect(onReady).toHaveBeenCalledTimes(1);
    expect(onReady).toHaveBeenCalledWith({ pageCount: 3, title: 'A title', author: 'A. Uthor' });
    expect(onFail).not.toHaveBeenCalled();
    unmount();
    await settle();
    expect(closed).toEqual(opened);
  });

  it('asks for the password until it is right', async () => {
    const { container, onReady, onFail } = show(file(PROTECTED));
    await settle();
    const enter = async (value: string) => {
      fireEvent.change(screen.getByLabelText(/password protected/), { target: { value } });
      fireEvent.click(screen.getByRole('button', { name: 'Open' }));
      await settle();
    };
    expect(screen.queryByRole('alert')).toBeNull();
    await enter('wrong');
    expect(screen.getByRole('alert').textContent).toContain('not correct');
    await enter('right');
    expect(container.querySelector('.uv-page')).not.toBeNull();
    expect(onReady).toHaveBeenCalledTimes(1);
    expect(onFail).not.toHaveBeenCalled();
  });

  it('reports a file that does not open, with its format', async () => {
    const { onFail } = show(file(DAMAGED));
    await settle();
    expect(onFail).toHaveBeenCalledWith(
      expect.objectContaining({ code: 'PARSE_FAILED', message: 'This presentation is damaged.', format: 'ppsx' }),
    );
  });

  it('closes every file it opened, whatever comes in between', async () => {
    const early = show(file());
    early.unmount(); // while it opens
    const strict = show(file(), true);
    strict.update(file());
    await settle();
    strict.update(file());
    await settle();
    strict.unmount();
    await settle();
    expect(opened.length).toBeGreaterThanOrEqual(3);
    expect([...closed].sort((a, b) => a - b)).toEqual(opened);
  });
});

describe('slides client', () => {
  it('asks for a slide once, and again only after it failed', async () => {
    const deck = await SlidesFile.open(file());
    const { signal } = new AbortController();
    await Promise.all([deck.text(1, signal), deck.links(1, signal), deck.text(1, signal)]);
    expect(asked.filter((method) => method === 'slide')).toHaveLength(2); // the first one came with the file
    await deck.text(0, signal);
    expect(asked.filter((method) => method === 'slide')).toHaveLength(2);
    expect(await deck.notes(0)).toBe('Notes of file 0.');
    deck.close();
    deck.close();
    await settle();
    expect(closed).toEqual(opened);
  });

  it('opens the file again when the engine had to be replaced', async () => {
    const deck = await SlidesFile.open(file());
    trapNext = true;
    expect(await deck.text(1, new AbortController().signal)).toEqual({ runs: [] });
    expect(opened).toHaveLength(2);
    deck.close();
  });

  it('gives a file that was opened early to one viewer, or closes it', async () => {
    const data = file();
    startSlidesRead(data);
    const taken = takeSlidesRead(data);
    expect(takeSlidesRead(data)).toBeUndefined();
    (await taken!.file).close();
    startSlidesRead(data);
    dropSlidesRead(data);
    await settle();
    expect([...closed].sort((a, b) => a - b)).toEqual(opened);
    startSlidesRead(file(DAMAGED)); // nobody takes it: no unhandled error
    await settle();
  });
});

describe('presentations next to each other', () => {
  it('never shows another file after the engine was replaced while this one was idle', async () => {
    const idle = await SlidesFile.open(file(0, 1));
    trapNext = true;
    await expect(SlidesFile.open(file(DAMAGED))).rejects.toThrow('damaged');
    const other = await SlidesFile.open(file(0, 2));
    expect(await idle.notes(0)).toBe('Notes of file 1.');
    expect(await other.notes(0)).toBe('Notes of file 2.');
    idle.close();
    expect(await other.notes(0)).toBe('Notes of file 2.');
    other.close();
  });

  it('opens a file although another one stopped the engine meanwhile', async () => {
    trapNext = true;
    const [bad, good] = [SlidesFile.open(file(DAMAGED)), SlidesFile.open(file(0, 5))];
    await expect(bad).rejects.toThrow('damaged');
    expect(await (await good).notes(0)).toBe('Notes of file 5.');
    (await good).close();
  });

  it('does not let a file that never opens hold up the next ones once it is closed', async () => {
    vi.useFakeTimers();
    try {
      const data = file(ENDLESS);
      startSlidesRead(data);
      const busy = workers[workers.length - 1];
      dropSlidesRead(data);
      await vi.advanceTimersByTimeAsync(10_000);
      expect(busy.terminated).toBe(true);
    } finally {
      vi.useRealTimers();
    }
  });
});
