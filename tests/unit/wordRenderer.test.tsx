// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ControlsContext, createControlsStore } from '../../src/core/controls';
import type { EngineRequest, EngineResponse } from '../../src/renderers/shared/engineProtocol';
import { dropWordRead, startWordRead, takeWordRead } from '../../src/renderers/word/preload';
import { warmUpFile } from '../../src/renderers/word/warmUp';
import { openWord, WordFile } from '../../src/renderers/word/wordClient';
import WordRenderer from '../../src/renderers/word/WordRenderer';

/** What the first byte of a test file says; the second one tells files apart. */
const PROTECTED = 1;
const DAMAGED = 2;
/** Its pages come one after the other, and the first changes when all are there. */
const LONG = 3;
const ENDLESS = 4;

let opened: number[] = [];
let closed: number[] = [];
let drawn: number[] = [];
let trapNext: string | null = null;
const workers: FakeWorker[] = [];

/** Display lists without a command: the header only, and the name of the file as their text. */
const emptyList = (name: number) => ({ words: Uint32Array.of(0x55564c01, 8, 8, 8, 0, 8, 0, 0), text: `${name}` });

/** A worker that answers like the engine. */
class FakeWorker {
  onmessage: ((event: { data: EngineResponse }) => void) | null = null;
  onerror = null;
  private readonly files = new Map<number, { kind: number; name: number; pages: number }>();
  terminated = false;
  /** Works on a call that never ends, so it hears nothing else. */
  private hangs = false;
  constructor() {
    workers.push(this);
  }
  terminate() {
    this.terminated = true;
  }
  postMessage(request: EngineRequest) {
    if (request.type !== 'call' || this.hangs) return;
    const answer = (response: object) =>
      setTimeout(() => this.onmessage?.({ data: { id: request.id, ...response } as never }));
    const refuse = (code: string | undefined, message: string, fatal = false) =>
      answer({ type: 'error', code, message, fatal });
    answer({ type: 'started' });
    const [id, second, password] = request.args as [number, ArrayBuffer | number, string?];
    if (trapNext === request.method) {
      trapNext = null;
      return refuse(undefined, 'unreachable', true);
    }
    if (request.method === 'open') {
      const [kind, name = 0] = new Uint8Array(second as ArrayBuffer);
      if (kind === DAMAGED) return refuse('damaged', 'This file is damaged.');
      if (kind === PROTECTED && password !== 'right') return refuse('password', 'This file is protected.');
      if (kind === ENDLESS) return void (this.hangs = true);
      opened.push(id);
      this.files.set(id, { kind, name, pages: 1 });
      const pages = { first: 0, sizes: Float32Array.of(600, 800, 0), complete: kind !== LONG };
      return answer({ type: 'result', value: { title: 'A title', author: '', savedPages: 9, pages } });
    }
    if (request.method === 'close') {
      if (this.files.delete(id)) closed.push(id);
      return answer({ type: 'result' });
    }
    const file = this.files.get(id);
    if (!file) return refuse('closed', 'This document was closed.');
    if (request.method === 'layout') {
      file.pages++;
      const complete = file.pages === 4;
      const count = complete ? 4 : 1;
      const sizes = Float32Array.from({ length: count * 3 }, (_, i) => [600, 800, complete && i < 3 ? 1 : 0][i % 3]);
      return answer({ type: 'result', value: { first: complete ? 0 : file.pages - 1, sizes, complete } });
    }
    drawn.push(second as number);
    return answer({ type: 'result', value: emptyList(file.name) });
  }
}

const settle = async () => {
  for (let i = 0; i < 16; i++) await act(() => new Promise((resolve) => setTimeout(resolve, 5)));
};
const file = (kind = 0, name = 0) => new Uint8Array([kind, name]).buffer;

function show(data: ArrayBuffer) {
  const [onReady, onFail, store] = [vi.fn(), vi.fn(), createControlsStore()];
  const element = (bytes: ArrayBuffer) => (
    <ControlsContext.Provider value={store}>
      <WordRenderer
        data={bytes}
        fileName="a.docx"
        format="docx"
        theme="light"
        initialPage={1}
        onReady={onReady}
        onFail={onFail}
      />
    </ControlsContext.Provider>
  );
  const view = render(element(data));
  return { ...view, store, onReady, onFail, update: (bytes: ArrayBuffer) => view.rerender(element(bytes)) };
}

beforeEach(() => {
  [opened, closed, drawn, trapNext] = [[], [], [], null];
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
  const context = new Proxy(
    { canvas: { width: 10, height: 10 }, getTransform: () => ({ a: 1, b: 0, c: 0, d: 1, e: 0, f: 0 }) },
    { get: (target, key) => (key in target ? target[key as 'canvas'] : () => undefined), set: () => true },
  );
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(context as never);
});
afterEach(async () => {
  cleanup();
  await settle();
  vi.restoreAllMocks();
});

describe('Word viewer', () => {
  it('shows a document, says so once, and closes it', async () => {
    const { onReady, onFail, unmount } = show(file());
    expect(screen.getByText(/Opening document/)).toBeTruthy();
    await settle();
    expect(drawn).toContain(0);
    expect(onReady).toHaveBeenCalledTimes(1);
    expect(onReady).toHaveBeenCalledWith({ pageCount: 1, title: 'A title', author: undefined });
    expect(onFail).not.toHaveBeenCalled();
    unmount();
    await settle();
    expect(closed).toEqual(opened);
  });

  it('shows the first page while the others are laid out', async () => {
    const { store, onReady } = show(file(LONG));
    await vi.waitFor(() => expect(onReady).toHaveBeenCalled());
    await vi.waitFor(() => expect(store.get().pageCount).toBe(4));
    // Page 1 changed when all pages were known: it says how many there are.
    await vi.waitFor(() => expect(drawn.filter((page) => page === 0).length).toBeGreaterThan(1));
  });

  it('keeps the pages it has when the rest cannot be laid out', async () => {
    const opening = WordFile.open(file(LONG));
    trapNext = 'layout';
    const document = await opening;
    await vi.waitFor(() => expect(document.known.complete).toBe(true));
    expect(document.known.pages.length).toBeGreaterThanOrEqual(1);
    document.close();
  });

  it('asks for the password until it is right', async () => {
    const { container, onReady, onFail } = show(file(PROTECTED));
    const type = async (password: string) => {
      fireEvent.change(container.querySelector('input')!, { target: { value: password } });
      fireEvent.submit(container.querySelector('form')!);
      await settle();
    };
    await settle();
    expect(screen.getByText(/password protected/)).toBeTruthy();
    expect(screen.queryByRole('alert')).toBeNull();
    await type('wrong');
    expect(screen.getByRole('alert').textContent).toMatch(/not correct/);
    await type('right');
    expect(onReady).toHaveBeenCalledTimes(1);
    expect(onFail).not.toHaveBeenCalled();
  });

  it('reports a damaged document', async () => {
    const { onFail, onReady } = show(file(DAMAGED));
    await settle();
    expect(onFail).toHaveBeenCalledWith(
      expect.objectContaining({ code: 'PARSE_FAILED', message: 'This file is damaged.', format: 'docx' }),
    );
    expect(onReady).not.toHaveBeenCalled();
  });

  it('closes every document that was replaced or left while it was opened', async () => {
    const { update, unmount } = show(file());
    update(file(LONG));
    await settle();
    update(file());
    unmount();
    await settle();
    expect([...closed].sort()).toEqual([...opened].sort());
    expect(opened.length).toBeGreaterThan(1);
  });

  it('opens the document again when its worker was replaced', async () => {
    const document = await WordFile.open(file());
    trapNext = 'draw';
    await expect(document.text(0, new AbortController().signal)).resolves.toEqual({ runs: [] });
    expect(opened).toHaveLength(2);
    document.close();
  });

  it('takes a document that was read before the viewer was shown, or drops it', async () => {
    const [taken, dropped] = [file(), file()];
    startWordRead(taken);
    startWordRead(dropped);
    const document = await takeWordRead(taken)?.file;
    expect(document).toBeInstanceOf(WordFile);
    expect(takeWordRead(taken)).toBeUndefined();
    dropWordRead(dropped);
    await settle();
    expect(closed).toHaveLength(1);
    document!.close();
  });
});

describe('Word files next to each other', () => {
  const { signal } = new AbortController();
  /** The fake engine tells which file a page is of in the text of its list, which holds no runs. */
  const nameOf = (document: WordFile) =>
    (document as unknown as { call: (method: string, args: number[], options: object) => Promise<{ text: string }> })
      .call('draw', [0], { signal })
      .then((list) => Number(list.text));

  it('never shows another file after the engine was replaced while this one was idle', async () => {
    const idle = await WordFile.open(file(0, 1));
    trapNext = 'open';
    await expect(WordFile.open(file(DAMAGED))).rejects.toThrow('damaged');
    const other = await WordFile.open(file(0, 2));
    expect(await nameOf(idle)).toBe(1);
    expect(await nameOf(other)).toBe(2);
    idle.close();
    expect(await nameOf(other)).toBe(2);
    other.close();
    await settle();
    expect(closed).toHaveLength(2);
  });

  it('opens a file although another one stopped the engine meanwhile', async () => {
    trapNext = 'open';
    const [bad, good] = [WordFile.open(file(DAMAGED)), WordFile.open(file(0, 5))];
    await expect(bad).rejects.toThrow('damaged');
    expect(await nameOf(await good)).toBe(5);
    (await good).close();
  });

  it('gives up a file that stops the engine every time', async () => {
    trapNext = 'open';
    const opening = WordFile.open(file());
    const trapAgain = vi.waitFor(() => expect(trapNext).toBeNull()).then(() => (trapNext = 'open'));
    await trapAgain;
    await expect(opening).rejects.toThrow();
  });

  it('does not let a file that never opens hold up the next ones once it is closed', async () => {
    vi.useFakeTimers();
    try {
      const opening = openWord(file(ENDLESS));
      opening.file.catch(() => undefined);
      const busy = workers[workers.length - 1];
      opening.drop();
      await vi.advanceTimersByTimeAsync(10_000);
      expect(busy.terminated).toBe(true);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe('warm-up document', () => {
  it('is an archive whose directory leads to its files', () => {
    const bytes = warmUpFile();
    const view = new DataView(bytes.buffer);
    const end = bytes.length - 22;
    expect(view.getUint32(end, true)).toBe(0x06054b50);
    let at = view.getUint32(end + 16, true);
    for (let i = 0; i < view.getUint16(end + 10, true); i++) {
      expect(view.getUint32(at, true)).toBe(0x02014b50);
      expect(view.getUint32(view.getUint32(at + 42, true), true)).toBe(0x04034b50);
      at += 46 + view.getUint16(at + 28, true);
    }
    expect(at).toBe(end);
  });
});
