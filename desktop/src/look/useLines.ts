import { useCallback, useLayoutEffect, useRef, useState } from 'react';

/** Rows above and below the screen that are there already. */
const SPARE = 8;

/** How a list is scrolled, how large it is, and how wide one of its letters is. */
export interface Page {
  top: number;
  height: number;
  width: number;
  letter: number;
}

/** The measures of a list of text. `ruler` is a hidden element with a hundred letters. */
export function usePage() {
  const box = useRef<HTMLDivElement>(null);
  const ruler = useRef<HTMLSpanElement>(null);
  const [page, setPage] = useState<Page>({ top: 0, height: 600, width: 0, letter: 0 });
  const look = useCallback(() => {
    const element = box.current;
    if (!element) return;
    const next: Page = { top: element.scrollTop, height: element.clientHeight, width: element.clientWidth, letter: (ruler.current?.getBoundingClientRect().width ?? 0) / 100 };
    setPage((now) => (now.top === next.top && now.height === next.height && now.width === next.width && now.letter === next.letter ? now : next));
  }, []);
  useLayoutEffect(() => {
    look();
    const observer = new ResizeObserver(look);
    observer.observe(box.current!);
    return () => observer.disconnect();
  }, [look]);
  return { box, ruler, page, look };
}

/** The first row that ends below `top`. `starts` has one more number than there are rows, the end of the last one. */
export function rowAt(starts: Float64Array, top: number): number {
  let [low, high] = [0, Math.max(starts.length - 2, 0)];
  while (low < high) {
    const middle = (low + high) >> 1;
    if (starts[middle + 1] > top) high = middle;
    else low = middle + 1;
  }
  return low;
}

/** The rows that are on the screen, and a few around them. */
export function rowsOn({ top, height }: Page, rowHeight: number, count: number): [from: number, to: number] {
  return [Math.max(0, Math.floor(top / rowHeight) - SPARE), Math.min(count, Math.ceil((top + height) / rowHeight) + SPARE)];
}
