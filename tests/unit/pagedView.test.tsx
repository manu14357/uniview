// @vitest-environment jsdom
import { act, cleanup, render } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ControlsContext, createControlsStore } from '../../src/core/controls';
import { covers, drawScale, firstPicture, MAX_SIDE, MAX_WHOLE_PIXELS, partToDraw, unrotated } from '../../src/renderers/pages/layout';
import { PagedView } from '../../src/renderers/pages/PagedView';
import { PageQueue, Work } from '../../src/renderers/pages/pageQueue';
import type { DrawArea, PagedSource, PageSize } from '../../src/renderers/pages/types';

const WIDTH = 1000;
const HEIGHT = 800;

interface Drawing {
  index: number;
  canvas: HTMLCanvasElement;
  area: DrawArea;
  signal: AbortSignal;
  finish: () => void;
  fail: (error: Error) => void;
}

/** A source whose drawings end when the test says so. */
function fakeSource(extra: Partial<PagedSource> = {}) {
  const drawings: Drawing[] = [];
  const source: PagedSource = {
    draw: (index, canvas, area, signal) =>
      new Promise<void>((resolve, reject) => {
        drawings.push({ index, canvas, area, signal, finish: resolve, fail: reject });
      }),
    ...extra,
  };
  return { source, drawings };
}

const flush = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));
const finish = async (...drawings: Drawing[]) => {
  for (const drawing of drawings) drawing.finish();
  await flush();
};
const a4 = (count: number): PageSize[] => Array.from({ length: count }, () => ({ width: 800, height: 1100 }));

function show(source: PagedSource | null, pages: PageSize[], props: Partial<Parameters<typeof PagedView>[0]> = {}) {
  const store = createControlsStore();
  const element = (next: Partial<Parameters<typeof PagedView>[0]> = {}) => (
    <ControlsContext.Provider value={store}>
      <PagedView source={source} pages={pages} label="Test document" {...props} {...next} />
    </ControlsContext.Provider>
  );
  const view = render(element());
  const scroller = view.container.querySelector<HTMLElement>('.uv-pages')!;
  const scrollTo = async (top: number) => {
    scroller.scrollTop = top;
    await act(async () => {
      scroller.dispatchEvent(new Event('scroll'));
      await new Promise((resolve) => setTimeout(resolve, 40));
    });
  };
  const shown = () => [...view.container.querySelectorAll('.uv-page')].map((page) => Number(page.getAttribute('data-page-number')));
  return { ...view, store, scroller, scrollTo, shown, update: (next: Partial<Parameters<typeof PagedView>[0]>) => view.rerender(element(next)) };
}

let resized: (() => void)[] = [];
let viewport = { width: WIDTH, height: HEIGHT };
beforeEach(() => {
  resized = [];
  viewport = { width: WIDTH, height: HEIGHT };
  vi.stubGlobal(
    'ResizeObserver',
    class {
      constructor(callback: () => void) {
        resized.push(callback);
      }
      observe() {}
      disconnect() {}
    },
  );
  vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockImplementation(() => viewport.width);
  vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockImplementation(() => viewport.height);
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
  vi.stubGlobal('devicePixelRatio', 1);
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('paged view', () => {
  it('shows the panel while there is no document, and no controls', async () => {
    const { container, store } = show(null, [], { children: <p>Opening</p> });
    await flush();
    expect(container.textContent).toBe('Opening');
    expect(store.get()).toEqual({});
  });

  it('draws only pages near the screen, the visible one first, and reports the first picture once', async () => {
    const { source, drawings } = fakeSource();
    const onShown = vi.fn();
    const { store, shown } = show(source, a4(500), { onShown });
    await flush();
    expect(shown()).toEqual([1]);
    expect(drawings.map((d) => d.index)).toEqual([0]);
    // Fit for a portrait page: the width, at most 150 %.
    expect(store.get()).toMatchObject({ page: 1, pageCount: 500, pageNoun: 'Page' });
    expect(store.get().zoom).toBeCloseTo((WIDTH - 48) / 800);
    expect(drawings[0].canvas.width).toBe(952);
    expect(onShown).not.toHaveBeenCalled();
    await finish(drawings[0]);
    expect(onShown).toHaveBeenCalledTimes(1);
  });

  it('goes on with the visible page when pages on the way scrolled past, and gives those up', async () => {
    const { source, drawings } = fakeSource();
    const { scrollTo, shown, store } = show(source, a4(500));
    await flush();
    await scrollTo(300_000);
    expect(drawings[0].signal.aborted).toBe(true);
    expect(shown()).not.toContain(1);
    const visible = store.get().page! - 1;
    expect(drawings[1].index).toBe(visible);
  });

  it('keeps the old picture, scaled, until the zoomed one is there', async () => {
    const { source, drawings } = fakeSource();
    const { container, store } = show(source, a4(1));
    await flush();
    await finish(drawings[0]);
    const old = container.querySelector('canvas');
    expect(old).toBe(drawings[0].canvas);
    act(() => store.get().zoomIn!());
    await act(() => new Promise((resolve) => setTimeout(resolve, 300)));
    expect(drawings).toHaveLength(2);
    expect(container.querySelectorAll('canvas')).toHaveLength(1);
    expect(container.querySelector('canvas')).toBe(old);
    await finish(drawings[1]);
    expect(container.querySelectorAll('canvas')).toHaveLength(1);
    expect(container.querySelector('canvas')).toBe(drawings[1].canvas);
    expect(old!.width).toBe(0); // memory given back
  });

  it('draws once for a burst of zoom steps', async () => {
    const { source, drawings } = fakeSource();
    const { store } = show(source, a4(1));
    await flush();
    await finish(drawings[0]);
    for (let i = 0; i < 4; i++) act(() => store.get().zoomOut!());
    await act(() => new Promise((resolve) => setTimeout(resolve, 300)));
    expect(drawings).toHaveLength(2);
    expect(store.get().zoom).toBeCloseTo((1.19) / 1.2 ** 4);
  });

  it('draws the visible part of a large page in full resolution over a smaller whole', async () => {
    const { source, drawings } = fakeSource();
    const { container, store } = show(source, a4(1));
    await flush();
    await finish(drawings[0]);
    while (store.get().zoom! < 8) act(() => store.get().zoomIn!());
    await act(() => new Promise((resolve) => setTimeout(resolve, 300)));
    const parts = drawings.slice(1).filter((d) => d.area.scale === 8);
    expect(parts).toHaveLength(1);
    expect(parts[0].canvas.width * parts[0].canvas.height).toBeLessThan(MAX_WHOLE_PIXELS);
    expect(parts[0].canvas.width).toBeGreaterThanOrEqual(WIDTH);
    for (const { canvas } of drawings.slice(1)) expect(canvas.width * canvas.height).toBeLessThan(MAX_WHOLE_PIXELS);
    await finish(...drawings.slice(1));
    expect(container.querySelectorAll('.uv-page-part')).toHaveLength(1);
    // The largest page a file can ask for does not ask for a larger canvas.
    expect(drawScale({ width: 1e7, height: 1e7 }, 8, 3).scale ** 2 * 1e14).toBeLessThan(MAX_WHOLE_PIXELS);
  });

  it('says so on a page that cannot be drawn, and still reports the document', async () => {
    vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    const { source, drawings } = fakeSource();
    const onShown = vi.fn();
    const { container } = show(source, a4(1), { onShown, noun: 'Slide' });
    await flush();
    drawings[0].fail(new Error('broken'));
    await flush();
    expect(container.textContent).toContain('This slide could not be drawn.');
    expect(onShown).toHaveBeenCalledTimes(1);
  });

  it('opens at the wanted page, also when it is laid out later', async () => {
    const { source } = fakeSource();
    const { scroller, update, store } = show(source, a4(3), { initialPage: 5, complete: false });
    await flush();
    expect(scroller.scrollTop).toBe(0);
    update({ pages: a4(9), complete: true });
    await flush();
    expect(scroller.scrollTop).toBeGreaterThan(4 * 1300);
    expect(store.get().pageCount).toBe(9);
  });

  it('stays at the same place when the window gets narrower', async () => {
    const { source } = fakeSource();
    const { scrollTo, store, scroller } = show(source, a4(100));
    await flush();
    await scrollTo(40_000);
    const { page } = store.get();
    viewport = { width: 500, height: HEIGHT };
    act(() => resized.forEach((callback) => callback()));
    await scrollTo(scroller.scrollTop);
    expect(scroller.scrollTop).toBeLessThan(25_000);
    expect(Math.abs(store.get().page! - page!)).toBeLessThanOrEqual(1);
  });

  it('turns the page without drawing a page that keeps its size again', async () => {
    const { source, drawings } = fakeSource();
    const { container, store } = show(source, [{ width: 500, height: 500 }]);
    await flush();
    await finish(drawings[0]);
    act(() => store.get().rotate!());
    await flush();
    expect(container.querySelector<HTMLElement>('.uv-page-paper')!.style.transform).toContain('rotate(90deg)');
    expect(drawings).toHaveLength(1);
  });

  it('draws a page again when it has changed', async () => {
    const { source, drawings } = fakeSource();
    const { update } = show(source, a4(2));
    await flush();
    await finish(drawings[0]);
    const before = drawings.length;
    update({ pages: [{ ...a4(1)[0], version: 1 }, ...a4(1)] });
    await flush();
    expect(drawings.slice(before).map((d) => d.index)).toEqual([0]);
  });

  it('puts the text over the page, line by line, and only follows safe links', async () => {
    const { source, drawings } = fakeSource({
      text: () =>
        Promise.resolve({
          runs: [
            { text: 'Hello ', x: 10, y: 20, width: 50, height: 12 },
            { text: 'world\n', x: 60, y: 20, width: 50, height: 12, angle: 90 },
            { text: 'شكرا', x: 60, y: 40, width: 50, height: 12, rtl: true },
            { text: 'lost', x: NaN, y: 40, width: 50, height: 12 },
          ],
        }),
      links: () =>
        Promise.resolve([
          { x: 0, y: 0, width: 80, height: 11, url: 'https://example.com/' },
          { x: 0, y: 20, width: 80, height: 11, url: 'javascript:alert(1)' },
          { x: 0, y: 40, width: 80, height: 11, page: 1, pageY: 550 },
        ]),
    });
    const { container, scroller } = show(source, a4(3));
    await flush();
    await finish(drawings[0]);
    await flush();
    const layer = container.querySelector('.uv-page-text')!;
    expect(layer.textContent).toBe('Hello worldشكرا');
    expect(layer.querySelectorAll('br')).toHaveLength(1);
    expect(layer.querySelectorAll('span')[1].style.transform).toContain('rotate(90deg)');
    expect(layer.querySelectorAll('span')[2].dir).toBe('rtl');
    const links = [...container.querySelectorAll<HTMLAnchorElement>('.uv-page-links a')];
    expect(links.map((a) => a.getAttribute('href'))).toEqual(['https://example.com/', '#page=2']);
    expect(links[0].rel).toContain('noopener');
    expect(links[0].style.width).toBe('10%');
    act(() => links[1].click());
    expect(scroller.scrollTop).toBeCloseTo(24 + 1309 + 16 + 550 * 1.19 - 12, 0);
  });

  describe('with wider pages further on', () => {
    const mixed: PageSize[] = [...a4(2), { width: 2000, height: 1100 }, { width: 500, height: 700 }];
    /** Where the middle of a page is, from the left edge of the view. */
    const middle = (scroller: HTMLElement, number: number) => {
      const page = scroller.querySelector<HTMLElement>(`[data-page-number="${number}"]`)!;
      return parseFloat(page.style.left) + parseFloat(page.style.width) / 2 - scroller.scrollLeft;
    };
    const resize = (width: number) => {
      viewport = { width, height: HEIGHT };
      act(() => resized.forEach((callback) => callback()));
    };
    const scrolled = (scroller: HTMLElement) =>
      act(async () => {
        scroller.dispatchEvent(new Event('scroll'));
        await new Promise((resolve) => setTimeout(resolve, 40));
      });

    it('opens centred on the first page', async () => {
      const { source } = fakeSource();
      const { scroller, scrollTo, shown } = show(source, mixed);
      await flush();
      // Also in a host page that is written from right to left.
      expect(scroller.dir).toBe('ltr');
      expect(scroller.scrollLeft).toBeGreaterThan(0);
      expect(Math.abs(middle(scroller, 1) - WIDTH / 2)).toBeLessThanOrEqual(1);
      await scrollTo(2000);
      expect(shown()).toEqual([2, 3]);
      for (const page of [2, 3]) expect(Math.abs(middle(scroller, page) - WIDTH / 2)).toBeLessThanOrEqual(1);
    });

    it('opens centred on another page', async () => {
      const { source } = fakeSource();
      const { scroller } = show(source, mixed, { initialPage: 4 });
      await flush();
      await scrolled(scroller);
      expect(Math.abs(middle(scroller, 4) - WIDTH / 2)).toBeLessThanOrEqual(1);
    });

    it('opens a page wider than the view at its left edge', async () => {
      const { source } = fakeSource();
      viewport = { width: 100, height: HEIGHT };
      const { scroller } = show(source, [{ width: 4000, height: 3000 }, { width: 8000, height: 3000 }]);
      await flush();
      const page = scroller.querySelector<HTMLElement>('.uv-page')!;
      expect(parseFloat(page.style.left) - scroller.scrollLeft).toBe(24);
    });

    it('stays centred when the wider page is laid out later', async () => {
      const { source } = fakeSource();
      const { scroller, update } = show(source, a4(2), { complete: false });
      await flush();
      expect(Math.abs(middle(scroller, 1) - WIDTH / 2)).toBeLessThanOrEqual(1);
      update({ pages: mixed, complete: true });
      await flush();
      expect(scroller.scrollLeft).toBeGreaterThan(0);
      expect(Math.abs(middle(scroller, 1) - WIDTH / 2)).toBeLessThanOrEqual(1);
    });

    it('stays where the reader scrolled sideways when more pages come', async () => {
      const { source } = fakeSource();
      const { scroller, update } = show(source, mixed.slice(0, 3), { complete: false });
      await flush();
      scroller.scrollLeft += 100;
      await scrolled(scroller);
      update({ pages: [...mixed.slice(0, 3), { width: 3000, height: 800 }], complete: true });
      await flush();
      expect(Math.abs(middle(scroller, 1) - WIDTH / 2 + 100)).toBeLessThanOrEqual(1);
    });

    it('stays centred when it is zoomed, turned and fitted', async () => {
      const { source } = fakeSource();
      const { scroller, store } = show(source, mixed);
      await flush();
      const steps = [
        () => store.get().zoomOut!(),
        () => store.get().zoomOut!(),
        () => store.get().zoomIn!(),
        () => store.get().fit!(),
        () => store.get().rotate!(),
        () => store.get().fit!(),
        () => store.get().rotate!(),
      ];
      for (const step of steps) {
        act(step);
        await scrolled(scroller);
        expect(Math.abs(middle(scroller, 1) - WIDTH / 2)).toBeLessThanOrEqual(1);
      }
    });

    it('keeps the point under the cursor on a page wider than the view', async () => {
      const { source } = fakeSource();
      const { scroller, store } = show(source, mixed);
      await flush();
      const wheel = async (clientX: number) => {
        act(() => void scroller.dispatchEvent(new WheelEvent('wheel', { deltaY: -200, ctrlKey: true, clientX, clientY: 100 })));
        await scrolled(scroller);
      };
      await wheel(300);
      const point = () => {
        const page = scroller.querySelector<HTMLElement>('.uv-page')!;
        return (scroller.scrollLeft + 300 - parseFloat(page.style.left)) / store.get().zoom!;
      };
      const before = point();
      await wheel(300);
      expect(Math.abs(point() - before)).toBeLessThanOrEqual(1);
    });

    it('stays centred when the window gets narrower and wider', async () => {
      const { source } = fakeSource();
      const { scroller } = show(source, mixed);
      await flush();
      for (const width of [500, 320, 700, 4000, 900]) {
        resize(width);
        await scrolled(scroller);
        expect(Math.abs(middle(scroller, 1) - width / 2)).toBeLessThanOrEqual(1);
      }
    });

    it('brings a page into view that is beside it', async () => {
      const { source } = fakeSource();
      const { scroller, store, scrollTo } = show(source, mixed);
      await flush();
      await scrollTo(2700);
      scroller.scrollLeft = 0;
      await scrolled(scroller);
      act(() => store.get().goToPage!(4));
      await scrolled(scroller);
      expect(Math.abs(middle(scroller, 4) - WIDTH / 2)).toBeLessThanOrEqual(1);
    });
  });

  it('says that a document is there although the view is hidden', async () => {
    viewport = { width: 0, height: 0 };
    const { source, drawings } = fakeSource();
    const onShown = vi.fn();
    show(source, a4(3), { onShown });
    await flush();
    expect(drawings).toHaveLength(0);
    expect(onShown).toHaveBeenCalledTimes(1);
    viewport = { width: WIDTH, height: HEIGHT };
    act(() => resized.forEach((callback) => callback()));
    await flush();
    await finish(...drawings);
    expect(onShown).toHaveBeenCalledTimes(1);
  });

  it('stays as it is while a host hides the view', async () => {
    const { source, drawings } = fakeSource();
    const { store, scrollTo, shown } = show(source, a4(9));
    await flush();
    await scrollTo(3000);
    await finish(...drawings);
    const [zoom, pages, drawn] = [store.get().zoom, shown(), drawings.length];
    const resize = (width: number, height: number) => {
      viewport = { width, height };
      act(() => resized.forEach((callback) => callback()));
    };
    resize(0, 0);
    expect(store.get().zoom).toBe(zoom);
    resize(WIDTH, HEIGHT);
    await flush();
    expect(shown()).toEqual(pages);
    expect(drawings).toHaveLength(drawn);
  });

  it('fits a page that is larger than the smallest zoom shows', async () => {
    const { source } = fakeSource();
    const { store, container } = show(source, [{ width: 40_000, height: 30_000 }]);
    await flush();
    const page = container.querySelector<HTMLElement>('.uv-page')!;
    expect(parseFloat(page.style.width)).toBeLessThanOrEqual(WIDTH - 48);
    act(() => store.get().zoomIn!());
    act(() => store.get().zoomOut!());
    act(() => store.get().zoomOut!());
    expect(store.get().zoom).toBeCloseTo((WIDTH - 48) / 40_000, 4);
  });

  it('zooms thousands of pages only as far as the browser can scroll', async () => {
    const { source } = fakeSource();
    const { store, scroller, scrollTo, shown } = show(source, a4(8000));
    await flush();
    for (let i = 0; i < 20; i++) act(() => store.get().zoomIn!());
    const content = scroller.querySelector<HTMLElement>('.uv-pages-content')!;
    expect(parseFloat(content.style.height)).toBeLessThan(17_895_000);
    act(() => store.get().goToPage!(8000));
    await scrollTo(scroller.scrollTop);
    expect(shown()).toContain(8000);
  });

  it('gives up everything when it closes', async () => {
    const { source, drawings } = fakeSource();
    const { unmount } = show(source, a4(5));
    await flush();
    unmount();
    expect(drawings.every((d) => d.signal.aborted)).toBe(true);
    expect(drawings.every((d) => d.canvas.width === 0)).toBe(true);
  });
});

describe('page queue', () => {
  it('orders by urgency when a job starts, not when it was asked for', async () => {
    let screen = 0;
    const queue = new PageQueue((index) => Math.abs(index - screen));
    const order: string[] = [];
    const ends: (() => void)[] = [];
    const add = (index: number, work: Work, signal = new AbortController().signal) =>
      queue.add({
        index,
        work,
        signal,
        run: () => {
          order.push(`${index}${Work[work]}`);
          return new Promise<void>((resolve) => ends.push(resolve));
        },
      });
    const given = new AbortController();
    for (const index of [3, 1, 0]) add(index, Work.Draw);
    add(0, Work.Text);
    add(2, Work.Draw, given.signal);
    await Promise.resolve();
    expect(order).toEqual(['0Draw', '0Text']);
    screen = 3;
    given.abort();
    ends[0]();
    ends[1]();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(order.slice(2)).toEqual(['3Draw', '1Draw']);
  });

  it('makes room when a running job is given up', async () => {
    const queue = new PageQueue(() => 0);
    const controllers = [new AbortController(), new AbortController()];
    const never = () => new Promise<void>(() => undefined);
    for (const { signal } of controllers) queue.add({ index: 0, work: Work.Draw, run: never, signal });
    const run = vi.fn(() => Promise.resolve());
    await Promise.resolve();
    queue.add({ index: 1, work: Work.Draw, run, signal: new AbortController().signal });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(run).not.toHaveBeenCalled();
    controllers[0].abort();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(run).toHaveBeenCalledTimes(1);
  });
});

describe('page layout', () => {
  it('tells an engine what the view will ask for first', async () => {
    const pages = [{ width: 613.3, height: 791.7 }, { width: 900, height: 400 }];
    for (const [width, height, dpr] of [[1400, 857, 1], [320, 500, 1.25], [1000, 700, 3], [30, 30, 2]]) {
      vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(width);
      vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(height);
      vi.stubGlobal('devicePixelRatio', dpr);
      const asked: object[] = [];
      const source: PagedSource = {
        draw: async (index, canvas, { scale }) => void (asked[index] ??= { width: canvas.width, height: canvas.height, scale }),
      };
      const { unmount } = render(<PagedView source={source} pages={pages} label="Test" />);
      await act(() => new Promise((resolve) => setTimeout(resolve, 5)));
      expect(asked[0]).toEqual(firstPicture(pages, 0, { width, height, dpr }));
      unmount();
    }
    expect(firstPicture(pages, 5, { width: 100, height: 100, dpr: 1 })).toBeNull();
    expect(firstPicture(pages, 0, { width: 0, height: 0, dpr: 1 })).toBeNull();
    vi.unstubAllGlobals();
  });

  it('finds the part of the page behind a turned view', () => {
    const page = { width: 100, height: 200 };
    // The top left corner of a page turned by 90 degrees is its bottom left corner.
    expect(unrotated({ x: 0, y: 0, width: 20, height: 10 }, page, 90)).toEqual({ x: 0, y: 180, width: 10, height: 20 });
    expect(unrotated({ x: 0, y: 0, width: 20, height: 10 }, page, 180)).toEqual({ x: 80, y: 190, width: 20, height: 10 });
    expect(unrotated({ x: 0, y: 0, width: 20, height: 10 }, page, 270)).toEqual({ x: 90, y: 0, width: 10, height: 20 });
  });

  it('keeps the canvas of a very long page within what browsers draw', () => {
    for (const page of [{ width: 13, height: 19_200 }, { width: 100_000, height: 2 }]) {
      const { scale, partial } = drawScale(page, 8, 2);
      expect(partial).toBe(true);
      expect(Math.max(page.width, page.height) * scale).toBeLessThanOrEqual(MAX_SIDE);
    }
    expect(drawScale({ width: 13, height: 19_200 }, 0.5, 1)).toEqual({ scale: 0.5, partial: false });
  });

  it('draws somewhat more than is visible, within the page', () => {
    const page = { width: 1000, height: 1000 };
    const visible = { x: 0, y: 400, width: 100, height: 100 };
    const part = partToDraw(page, visible, 4);
    expect(part).toEqual({ x: 0, y: 1500, width: 500, height: 600 });
    expect(covers(part, { x: 0, y: 1600, width: 400, height: 400 })).toBe(true);
    expect(covers(part, { x: 0, y: 1400, width: 400, height: 400 })).toBe(false);
  });
});
