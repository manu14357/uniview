// @vitest-environment jsdom
import { act, cleanup, fireEvent, render } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { MAX_HEIGHT } from '../../src/renderers/text/longScroll';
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
  const rows = Array.from({ length: LINES }, () => 'x');
  const text = { rows, lineOf: null, lineCount: LINES, longest: 1 };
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
