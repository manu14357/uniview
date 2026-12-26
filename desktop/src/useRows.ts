import { useCallback, useLayoutEffect, useRef, useState } from 'react';

/** Rows above and below the screen that are there already. */
const SPARE = 2;

/** Only the rows on the screen are in the page: a folder can have thousands of files. */
export function useRows(count: number, { width, height }: { width: number; height: number }) {
  const ref = useRef<HTMLDivElement>(null);
  const [view, setView] = useState({ top: 0, height: 800, columns: 1 });
  const measure = useCallback(() => {
    const element = ref.current;
    if (!element) return;
    const style = getComputedStyle(element);
    const inside = element.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
    const columns = width ? Math.max(1, Math.floor(inside / width)) : 1;
    const next = { top: element.scrollTop, height: element.clientHeight, columns };
    setView((now) => (now.top === next.top && now.height === next.height && now.columns === columns ? now : next));
  }, [width]);
  useLayoutEffect(() => {
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(ref.current!);
    return () => observer.disconnect();
  }, [measure]);

  const rows = Math.ceil(count / view.columns);
  const first = Math.max(0, Math.floor(view.top / height) - SPARE);
  const last = Math.min(rows, Math.ceil((view.top + view.height) / height) + SPARE);
  const show = useCallback(
    (index: number) => {
      const element = ref.current;
      if (!element) return;
      const top = Math.floor(index / view.columns) * height;
      if (top < element.scrollTop) element.scrollTop = top;
      else if (top + height > element.scrollTop + element.clientHeight - 24) element.scrollTop = top + height - element.clientHeight + 24;
    },
    [height, view.columns],
  );
  return {
    ref,
    onScroll: measure,
    columns: view.columns,
    /** The entries to put into the page, and how far down the first of them is. */
    from: first * view.columns,
    to: Math.min(count, last * view.columns),
    offset: first * height,
    total: rows * height,
    show,
  };
}
