// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { StrictMode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ControlsContext, createControlsStore } from '../../src/core/controls';
import type { EngineRequest, EngineResponse } from '../../src/renderers/shared/engineProtocol';
import { dropSlidesRead, startSlidesRead, takeSlidesRead } from '../../src/renderers/slides/preload';
import { SlidesFile } from '../../src/renderers/slides/slidesClient';
import SlidesRenderer from '../../src/renderers/slides/SlidesRenderer';

/** A worker that answers like the engine, for files whose only byte says what they are. */
const PROTECTED = 1;
const DAMAGED = 2;
let opened: number[] = [];
let closed: number[] = [];
let asked: string[] = [];
let trapNext = false;

/** An empty display list. */
const EMPTY = { words: new Uint32Array([0x5556_4c01, 4, 4, 0]), text: '' };

class FakeWorker {
  onmessage: ((event: { data: EngineResponse }) => void) | null = null;
  onerror = null;
  private readonly documents = new Set<number>();
  terminate() {}
  postMessage(request: EngineRequest) {
    if (request.type !== 'call') return;
    const answer = (response: object) => setTimeout(() => this.onmessage?.({ data: { id: request.id, ...response } as never }));
    const refuse = (code: string | undefined, message: string, fatal = false) => answer({ type: 'error', code, message, fatal });
    const [first, second] = request.args as [ArrayBuffer | number, string];
    asked.push(request.method);
    if (trapNext && request.method !== 'close') {
      trapNext = false;
      return refuse(undefined, 'unreachable', true);
    }
    if (request.method === 'open') {
      const [kind] = new Uint8Array(first as ArrayBuffer);
      if (kind === DAMAGED) return refuse('damaged', 'This presentation is damaged.');
      if (kind === PROTECTED && second !== 'right') return refuse('password', 'This file is protected.');
      const id = opened.length + 1;
      opened.push(id);
      this.documents.add(id);
      return answer({ type: 'result', value: { id, slides: 3, width: 960, height: 540, title: 'A title', author: 'A. Uthor' } });
    }
    if (request.method === 'close') {
      closed.push(first as number);
      this.documents.delete(first as number);
      return answer({ type: 'result' });
    }
    if (!this.documents.has(first as number)) return refuse(undefined, 'The presentation was closed.');
    return answer({ type: 'result', value: request.method === 'slide' ? EMPTY : request.method === 'notes' ? 'Say hello.' : null });
  }
}

const settle = async () => {
  for (let i = 0; i < 12; i++) await act(() => new Promise((resolve) => setTimeout(resolve, 5)));
};
const file = (kind = 0) => new Uint8Array([kind]).buffer;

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
    expect([...closed].sort()).toEqual(opened);
  });
});

describe('slides client', () => {
  it('asks for a slide once, and again only after it failed', async () => {
    const deck = await SlidesFile.open(file());
    const { signal } = new AbortController();
    await Promise.all([deck.text(1, signal), deck.links(1, signal), deck.text(1, signal)]);
    expect(asked.filter((method) => method === 'slide')).toHaveLength(1);
    expect(await deck.notes(0)).toBe('Say hello.');
    deck.close();
    deck.close();
    await settle();
    expect(closed).toEqual(opened);
  });

  it('opens the file again when the engine had to be replaced', async () => {
    const deck = await SlidesFile.open(file());
    trapNext = true;
    expect(await deck.text(0, new AbortController().signal)).toEqual({ runs: [] });
    expect(opened).toHaveLength(2);
    deck.close();
  });

  it('gives a file that was opened early to one viewer, or closes it', async () => {
    const data = file();
    startSlidesRead(data);
    const taken = takeSlidesRead(data);
    expect(takeSlidesRead(data)).toBeUndefined();
    (await taken)!.close();
    startSlidesRead(data);
    dropSlidesRead(data);
    await settle();
    expect([...closed].sort()).toEqual(opened);
    startSlidesRead(file(DAMAGED)); // nobody takes it: no unhandled error
    await settle();
  });
});
