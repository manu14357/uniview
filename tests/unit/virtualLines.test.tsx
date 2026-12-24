// @vitest-environment jsdom
import { act, cleanup, fireEvent, render } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { MAX_HEIGHT } from '../../src/renderers/text/longScroll';
import { searchPattern, TextRows } from '../../src/renderers/text/rows';
import { VirtualLines } from '../../src/renderers/text/VirtualLines';

const VIEW = 600;
const LINES = 1_500_000;

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal(
    'ResizeObserver',
    class {
      observe() {}
      disconnect() {}
    },
  );
  vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(VIEW);
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it('does not undo a move of the scroll bar that it has not been told about yet', () => {
  const text = TextRows.of('x\n'.repeat(LINES - 1) + 'x');
  const { container } = render(<VirtualLines text={text} zoom={1} pattern={null} activeRow={-1} gutter={7} />);
  const scroller = container.querySelector('.uv-text-scroll')!;
  const firstLine = () => Number(container.querySelector('.uv-line-no')!.textContent);

  scroller.scrollTop = MAX_HEIGHT - VIEW;
  fireEvent.scroll(scroller);
  expect(firstLine()).toBeGreaterThan(LINES * 0.99);

  // Dragged on, and the bar is put right before the browser reports it.
  scroller.scrollTop = MAX_HEIGHT / 2;
  act(() => void vi.advanceTimersByTime(1000));
  fireEvent.scroll(scroller);
  expect(firstLine() / LINES).toBeCloseTo(0.5, 2);
  act(() => void vi.advanceTimersByTime(1000));
  expect(firstLine() / LINES).toBeCloseTo(0.5, 2);
});

describe('a match in a long line', () => {
  const WIDTH = 500;
  const LETTER = 8;
  const NUMBERS = 40;
  const line = (at: number, length = 9000) => `${'-'.repeat(at)}match${'-'.repeat(length - at)}`;
  const lines = Array.from({ length: 1000 }, () => 'short');
  Object.assign(lines, { 2: line(4), 3: line(5000), 900: line(8000), 901: line(8010) });

  beforeEach(() => {
    vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(WIDTH);
    // jsdom lays nothing out: letters of one width, behind the line numbers.
    vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
      if (this.matches('.uv-line-no')) return new DOMRect(0, 0, NUMBERS, 20);
      if (!this.matches('mark')) return new DOMRect(0, 0, WIDTH, VIEW);
      let before = 0;
      for (let node = this.previousSibling; node; node = node.previousSibling) before += node.textContent!.length;
      const scroller = this.closest('.uv-text-scroll')!;
      return new DOMRect(NUMBERS + before * LETTER - scroller.scrollLeft, 0, this.textContent!.length * LETTER, 20);
    });
  });

  const setUp = (text: TextRows) => {
    const view = (activeRow: number, query = 'match') => (
      <VirtualLines text={text} zoom={1} pattern={patterns(query)} activeRow={activeRow} gutter={5} />
    );
    const known = new Map<string, RegExp | null>();
    const patterns = (query: string) => known.get(query) ?? known.set(query, searchPattern(query)).get(query)!;
    const { container, rerender } = render(view(-1));
    const scroller = container.querySelector('.uv-text-scroll')!;
    /** Where the match is in the part that the line numbers leave free. */
    const place = () => container.querySelector('.uv-mark-active')!.getBoundingClientRect().left - NUMBERS;
    return { scroller, place, show: (row: number, query?: string) => rerender(view(row, query)) };
  };

  it.each([
    ['in one text', () => TextRows.of(lines.join('\n'))],
    [
      'in a text read in pieces',
      () => {
        const rows = new TextRows();
        for (let i = 0; i < lines.length; i += 100) rows.add(lines.slice(i, i + 100).join('\n') + (i < 900 ? '\n' : ''));
        rows.finish();
        return rows;
      },
    ],
  ])('comes into view sideways, %s', (_, textOf) => {
    const { scroller, place, show } = setUp(textOf());
    show(3);
    expect(place()).toBeCloseTo((WIDTH - NUMBERS) / 3, 0);
    // Far below, where the row is not in the page yet.
    show(900);
    expect(place()).toBeCloseTo((WIDTH - NUMBERS) / 3, 0);
    // One that can be seen moves nothing.
    const before = scroller.scrollLeft;
    show(901);
    expect(scroller.scrollLeft).toBe(before);
    show(2);
    expect(place()).toBeGreaterThanOrEqual(0);
  });

  it('is followed as the words change, but not when the reader moves on', () => {
    const { scroller, place, show } = setUp(TextRows.of(`a${line(3000)}match and more${line(10)}`));
    show(0, 'a');
    expect(scroller.scrollLeft).toBe(0);
    show(0, 'match and');
    expect(place()).toBeCloseTo((WIDTH - NUMBERS) / 3, 0);
    scroller.scrollLeft = 0;
    scroller.scrollTop = 10;
    fireEvent.scroll(scroller);
    expect(scroller.scrollLeft).toBe(0);
  });
});
