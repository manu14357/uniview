// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { StrictMode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ControlsContext, createControlsStore } from '../../src/core/controls';
import { PdfFile } from '../../src/renderers/pdf/pdfClient';
import PdfRenderer from '../../src/renderers/pdf/PdfRenderer';
import { dropPdfRead, startPdfRead, takePdfRead } from '../../src/renderers/pdf/preload';
import type { EngineRequest, EngineResponse } from '../../src/renderers/shared/engineProtocol';

/** A worker that answers like the engine, for files whose first byte says what they are, and the second who they are. */
const PROTECTED = 1;
const DAMAGED = 2;
const ENDLESS = 3;
let opened: number[] = [];
let closed: number[] = [];
const workers: FakeWorker[] = [];
let trapNext = false;
/** The scale of the page that the worker draws before it is asked, if it does. */
let earlyScale: number | null = null;
let drawn = 0;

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
    if (trapNext && request.method !== 'close') {
      trapNext = false;
      return refuse(undefined, 'unreachable', true);
    }
    if (request.method === 'open') {
      const [kind, name = 0] = new Uint8Array(data);
      if (kind === ENDLESS) return answer({ type: 'started' });
      if (kind === DAMAGED) return refuse('damaged', 'This PDF is damaged.');
      if (kind === PROTECTED && password !== 'right') return refuse('password', 'This PDF is password protected.');
      opened.push(id);
      this.documents.set(id, name);
      return answer({ type: 'result', value: { pages: [{ width: 600, height: 800 }], title: 'A title', author: 'A. Uthor' } });
    }
    if (request.method === 'close') {
      if (this.documents.delete(id)) closed.push(id);
      return answer({ type: 'result' });
    }
    if (!this.documents.has(id)) return refuse('closed', 'The document was closed.');
    if (request.method === 'first') {
      const scale = earlyScale;
      const pixels = new Uint8ClampedArray(4);
      return answer({ type: 'result', value: scale && { index: 0, scale, width: 600 * scale, height: 800 * scale, pixels } });
    }
    if (request.method === 'draw') drawn++;
    const value = request.method === 'draw' ? new Uint8ClampedArray(4) : request.method === 'text' ? { runs: [this.documents.get(id)] } : [];
    return answer({ type: 'result', value });
  }
}

const settle = async () => {
  for (let i = 0; i < 12; i++) await act(() => new Promise((resolve) => setTimeout(resolve, 5)));
};
const file = (kind = 0, name = 0) => new Uint8Array([kind, name]).buffer;

function show(data: ArrayBuffer, strict = false) {
  const onReady = vi.fn();
  const onFail = vi.fn();
  const element = (bytes: ArrayBuffer) => {
    const view = (
      <ControlsContext.Provider value={store}>
        <PdfRenderer data={bytes} fileName="a.pdf" format="pdf" theme="light" initialPage={1} onReady={onReady} onFail={onFail} />
      </ControlsContext.Provider>
    );
    return strict ? <StrictMode>{view}</StrictMode> : view;
  };
  const store = createControlsStore();
  const view = render(element(data));
  return { ...view, onReady, onFail, update: (bytes: ArrayBuffer) => view.rerender(element(bytes)) };
}

beforeEach(() => {
  opened = [];
  closed = [];
  trapNext = false;
  earlyScale = null;
  drawn = 0;
  vi.stubGlobal('Worker', FakeWorker);
  vi.stubGlobal(
    'ImageData',
    class {
      constructor(readonly data: Uint8ClampedArray) {}
    },
  );
  vi.stubGlobal(
    'ResizeObserver',
    class {
      observe() {}
      disconnect() {}
    },
  );
  vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(1000);
  vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(700);
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({ putImageData: () => undefined } as never);
});
afterEach(async () => {
  cleanup();
  await settle();
  vi.restoreAllMocks();
});

describe('PDF viewer', () => {
  it('shows the pages and says so once', async () => {
    const { container, onReady, onFail, unmount } = show(file());
    expect(screen.getByText(/Opening PDF/)).toBeTruthy();
    await settle();
    expect(container.querySelectorAll('.uv-page canvas')).toHaveLength(1);
    expect(onReady).toHaveBeenCalledTimes(1);
    expect(onReady).toHaveBeenCalledWith({ pageCount: 1, title: 'A title', author: 'A. Uthor' });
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

  it('reports a file that does not open', async () => {
    const { onFail } = show(file(DAMAGED));
    await settle();
    expect(onFail).toHaveBeenCalledWith(expect.objectContaining({ code: 'PARSE_FAILED', message: 'This PDF is damaged.', format: 'pdf' }));
  });

  it('closes a file that opens after the viewer went away', async () => {
    const { unmount, onReady } = show(file());
    unmount();
    await settle();
    expect(opened).toHaveLength(1);
    expect(closed).toEqual(opened);
    expect(onReady).not.toHaveBeenCalled();
  });

  it('leaves one file open in strict mode, and none after another file and the end', async () => {
    const { update, unmount, container } = show(file(), true);
    await settle();
    expect(opened.length - closed.length).toBe(1);
    update(file());
    await settle();
    expect(opened.length - closed.length).toBe(1);
    expect(container.querySelectorAll('.uv-page')).toHaveLength(1);
    unmount();
    await settle();
    expect(closed.length).toBe(opened.length);
  });

  it('opens the file again when the engine had to be replaced', async () => {
    const { container } = show(file());
    await settle();
    const pdf = await PdfFile.open(file());
    const before = workers.length;
    trapNext = true;
    const { signal } = new AbortController();
    expect(await pdf.text(0, signal)).toEqual({ runs: [0] });
    expect(workers.length).toBe(before + 1);
    pdf.close();
    expect(container.querySelector('.uv-page')).not.toBeNull();
  });
});

describe('PDF files next to each other', () => {
  const { signal } = new AbortController();

  it('never shows another file after the engine was replaced while this one was idle', async () => {
    const idle = await PdfFile.open(file(0, 1));
    trapNext = true;
    await expect(PdfFile.open(file(DAMAGED))).rejects.toThrow('damaged');
    const other = await PdfFile.open(file(0, 2));
    expect(await idle.text(0, signal)).toEqual({ runs: [1] });
    expect(await other.text(0, signal)).toEqual({ runs: [2] });
    idle.close();
    expect(await other.text(0, signal)).toEqual({ runs: [2] });
    other.close();
  });

  it('opens a file although another one stopped the engine meanwhile', async () => {
    trapNext = true;
    const [bad, good] = [PdfFile.open(file(DAMAGED)), PdfFile.open(file(0, 5))];
    await expect(bad).rejects.toThrow('damaged');
    expect(await (await good).text(0, signal)).toEqual({ runs: [5] });
    (await good).close();
  });

  it('does not let a file that never opens hold up the next ones once it is closed', async () => {
    vi.useFakeTimers();
    try {
      const data = file(ENDLESS);
      startPdfRead(data);
      const busy = workers[workers.length - 1];
      dropPdfRead(data);
      await vi.advanceTimersByTimeAsync(10_000);
      expect(busy.terminated).toBe(true);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe('reading before the viewer is there', () => {
  it('hands the file over once', async () => {
    const data = file();
    startPdfRead(data);
    const { container, unmount } = show(data);
    await settle();
    expect(opened).toHaveLength(1);
    expect(container.querySelector('.uv-page')).not.toBeNull();
    expect(takePdfRead(data)).toBeUndefined();
    unmount();
  });

  it('shows the page that came with the file, unless it has another size', async () => {
    for (const [scale, draws] of [[1.5, 0], [1.4, 1]]) {
      earlyScale = scale;
      drawn = 0;
      const data = file();
      startPdfRead(data, 'pdf', 1, { width: 1000, height: 700, dpr: 1 });
      const { container, onReady, unmount } = show(data);
      await settle();
      expect(container.querySelector('.uv-page-pending')).toBeNull();
      expect(onReady).toHaveBeenCalledOnce();
      expect(drawn).toBe(draws);
      unmount();
    }
  });

  it('closes a file nobody took', async () => {
    const data = file();
    startPdfRead(data);
    dropPdfRead(data);
    startPdfRead(file(DAMAGED)); // its refusal is nobody's business
    await settle();
    expect(opened).toHaveLength(1);
    expect(closed).toEqual(opened);
    expect(() => dropPdfRead(data)).not.toThrow();
  });
});
