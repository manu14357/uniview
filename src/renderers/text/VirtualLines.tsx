import { memo, useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { useElementSize } from '../../core/hooks';
import { scrolled, toBar, type ScrollSpan } from './longScroll';
import { FONT_SIZE, LINE_HEIGHT, RowContent, type RowsProps } from './Row';

/** Rows kept ready above and below the visible ones. */
const SPARE = 20;
/** The scroll bar is put right this long after the last movement, in ms. */
const SETTLE = 150;

/** Rows of one height: only the ones in view are in the page. */
export const VirtualLines = memo(function VirtualLines({ text, zoom, pattern, activeRow, gutter }: RowsProps) {
  const [scrollRef, size] = useElementSize<HTMLDivElement>();
  const lineHeight = LINE_HEIGHT * zoom;
  const total = text.count * lineHeight + 16;
  const view = size.height;
  const span: ScrollSpan = { total, view };
  /** `bar` is where the element is scrolled to, `top` where the text is. */
  const [place, setPlace] = useState({ bar: 0, top: 0 });
  const current = useRef(place);
  const settling = useRef(0);

  const put = useCallback((next: { bar: number; top: number }) => {
    current.current = next;
    setPlace(next);
  }, []);

  const goTo = useCallback(
    (to: number) => {
      const el = scrollRef.current;
      if (!el) return;
      const top = Math.max(0, Math.min(to, total - view));
      el.scrollTop = toBar(top, { total, view });
      // Browsers round it.
      put({ bar: el.scrollTop, top });
    },
    [put, scrollRef, total, view],
  );

  const onScroll = () => {
    const bar = scrollRef.current!.scrollTop;
    if (bar === current.current.bar) return;
    put({ bar, top: scrolled(current.current, bar, span) });
    window.clearTimeout(settling.current);
    settling.current = window.setTimeout(() => {
      // Moved again already: the browser reports it in a moment.
      if (scrollRef.current?.scrollTop === current.current.bar) goTo(current.current.top);
    }, SETTLE);
  };
  useEffect(() => () => window.clearTimeout(settling.current), []);

  // The first line stays where it is when the letters change size.
  const heightBefore = useRef(lineHeight);
  useLayoutEffect(() => {
    if (heightBefore.current === lineHeight) return;
    goTo((current.current.top * lineHeight) / heightBefore.current);
    heightBefore.current = lineHeight;
  }, [goTo, lineHeight]);

  // How far to the side a match is, only the browser can tell, once its row is in the page.
  const isMatchWanted = useRef(false);
  const showMatch = useCallback(() => {
    const el = scrollRef.current;
    const mark = el?.querySelector('.uv-mark-active');
    if (!el || !mark || !isMatchWanted.current) return;
    isMatchWanted.current = false;
    // The line numbers stay at the left, over the text.
    const covered = mark.closest('.uv-line')?.querySelector('.uv-line-no')?.getBoundingClientRect().width ?? 0;
    const { left, right } = mark.getBoundingClientRect();
    const from = left - el.getBoundingClientRect().left - covered;
    const width = el.clientWidth - covered;
    if (from < 0 || from + right - left > width) el.scrollLeft += from - width / 3;
  }, [scrollRef]);
  useEffect(() => {
    isMatchWanted.current = activeRow >= 0;
    if (activeRow < 0) return;
    const y = activeRow * lineHeight;
    const { top } = current.current;
    if (y < top || y > top + view - lineHeight) goTo(y - view / 3);
    showMatch();
    // Only other words or a step to another match move the text.
  }, [activeRow, pattern, text]); // eslint-disable-line react-hooks/exhaustive-deps
  useLayoutEffect(showMatch, [place, showMatch]);

  const first = Math.max(0, Math.floor(place.top / lineHeight) - SPARE);
  const last = Math.min(text.count, Math.ceil((place.top + view) / lineHeight) + SPARE);
  const shown = [];
  for (let row = first; row < last; row++) {
    shown.push(
      <div key={row} className="uv-line" style={{ top: place.bar + row * lineHeight - place.top, height: lineHeight }}>
        <RowContent text={text} row={row} pattern={pattern} active={row === activeRow} gutter={gutter} />
      </div>,
    );
  }
  return (
    <div
      ref={scrollRef}
      className="uv-text-scroll"
      tabIndex={0}
      onScroll={onScroll}
      style={{ fontSize: FONT_SIZE * zoom, lineHeight: `${lineHeight}px` }}
    >
      <div
        className="uv-text-sizer"
        style={{ height: toBar(total, { total, view: 0 }), minWidth: `calc(${gutter + text.longest + 4}ch + 32px)` }}
      >
        {shown}
      </div>
    </div>
  );
});
