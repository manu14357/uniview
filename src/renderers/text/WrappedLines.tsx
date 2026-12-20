import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { useElementSize } from '../../core/hooks';
import { FONT_SIZE, LINE_HEIGHT, RowContent, type RowsProps } from './Row';
import type { TextRows } from './rows';

/** A block has at most this many rows and characters. */
const BLOCK_ROWS = 200;
const BLOCK_CHARACTERS = 40_000;
/** Width of a letter of the monospaced font, in parts of its size. */
const LETTER = 0.6;
/** Blocks this close to the view are in the page, in pixels. */
const NEAR = 1500;

interface Block {
  first: number;
  end: number;
}

function blocksOf({ rows }: TextRows): Block[] {
  const blocks: Block[] = [];
  let first = 0;
  let characters = 0;
  for (let row = 0; row < rows.length; row++) {
    characters += rows[row].length;
    if (row + 1 - first < BLOCK_ROWS && characters < BLOCK_CHARACTERS && row + 1 < rows.length) continue;
    blocks.push({ first, end: row + 1 });
    first = row + 1;
    characters = 0;
  }
  return blocks;
}

type Watch = (element: Element, near: (near: boolean, height: number) => void) => () => void;

interface BlockProps extends RowsProps {
  block: Block;
  /** Height to keep free until the block is laid out. */
  guess: number;
  watch: Watch;
  /** Called when the block may have got another height. */
  onLayout: () => void;
}

/** Some rows, laid out only while they are near the view. */
const RowBlock = memo(function RowBlock({ block, guess, watch, onLayout, activeRow, ...row }: BlockProps) {
  const ref = useRef<HTMLDivElement>(null);
  // The first block is there from the start: waiting for the observer would show an empty page.
  const [near, setNear] = useState(block.first === 0);
  const [height, setHeight] = useState<number | null>(null);
  const laidOut = useRef(near);
  useEffect(
    () =>
      watch(ref.current!, (isNear, now) => {
        if (laidOut.current && !isNear) setHeight(now);
        laidOut.current = isNear;
        setNear(isNear);
      }),
    [watch],
  );
  const shown = near || activeRow >= 0;
  useLayoutEffect(onLayout, [shown, height, guess, onLayout]);
  const rows = [];
  for (let i = block.first; shown && i < block.end; i++) {
    rows.push(
      <div key={i} className="uv-wline" data-row={i}>
        <RowContent {...row} row={i} active={i === activeRow} />
      </div>,
    );
  }
  return (
    <div ref={ref} style={shown ? undefined : { height: height ?? guess }}>
      {rows}
    </div>
  );
});

/** Rows as high as their text needs. */
export const WrappedLines = memo(function WrappedLines({ text, zoom, pattern, activeRow, gutter }: RowsProps) {
  const [scrollRef, size] = useElementSize<HTMLDivElement>();
  const blocks = useMemo(() => blocksOf(text), [text]);

  const watchers = useRef(new Map<Element, (near: boolean, height: number) => void>());
  const observer = useRef<IntersectionObserver | null>(null);
  const watch = useCallback<Watch>(
    (element, near) => {
      // Blocks ask for it in their effects, which run before those of this component.
      observer.current ??= new IntersectionObserver(
        (entries) => {
          for (const entry of entries) {
            watchers.current.get(entry.target)?.(entry.isIntersecting, entry.boundingClientRect.height);
          }
        },
        { root: scrollRef.current, rootMargin: `${NEAR}px 0px` },
      );
      const using = observer.current;
      watchers.current.set(element, near);
      using.observe(element);
      return () => {
        watchers.current.delete(element);
        using.unobserve(element);
      };
    },
    [scrollRef],
  );

  // Blocks near a match are laid out after the view came to it, and are seldom as high as was
  // guessed. So the view stays at the match until the reader moves it.
  const atMatch = useRef(false);
  const showMatch = useCallback(() => {
    const view = scrollRef.current;
    const mark = view?.querySelector('.uv-mark-active');
    if (!view || !mark || !atMatch.current) return;
    const { top, height } = mark.getBoundingClientRect();
    view.scrollTop += top + height / 2 - view.getBoundingClientRect().top - view.clientHeight / 2;
  }, [scrollRef]);
  useLayoutEffect(() => {
    atMatch.current = activeRow >= 0;
    showMatch();
  }, [activeRow, pattern, text, showMatch]);
  const leaveMatch = () => {
    atMatch.current = false;
  };

  const lineHeight = LINE_HEIGHT * zoom;
  const letters = Math.max(10, size.width / (FONT_SIZE * zoom * LETTER) - gutter - 4);
  const guesses = useMemo(
    () =>
      blocks.map(({ first, end }) => {
        let lines = 0;
        for (let row = first; row < end; row++) lines += Math.max(1, Math.ceil(text.rows[row].length / letters));
        return lines * lineHeight;
      }),
    [blocks, letters, lineHeight, text],
  );

  return (
    <div
      ref={scrollRef}
      className="uv-text-scroll uv-text-wrap"
      tabIndex={0}
      onWheel={leaveMatch}
      onTouchMove={leaveMatch}
      onPointerDown={leaveMatch}
      onKeyDown={leaveMatch}
      style={{ fontSize: FONT_SIZE * zoom, lineHeight: `${lineHeight}px` }}
    >
      {blocks.map((block, i) => (
        <RowBlock
          key={block.first}
          block={block}
          guess={guesses[i]}
          watch={watch}
          onLayout={showMatch}
          text={text}
          zoom={zoom}
          pattern={pattern}
          gutter={gutter}
          activeRow={activeRow >= block.first && activeRow < block.end ? activeRow : -1}
        />
      ))}
    </div>
  );
});
