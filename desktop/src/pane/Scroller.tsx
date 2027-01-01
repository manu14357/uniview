import {
  forwardRef,
  useCallback,
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type MouseEvent,
  type MutableRefObject,
  type PointerEvent,
  type ReactNode,
} from 'react';
import type { Section } from '../state/order';
import type { Point } from '../types';
import { drawBand } from './band';
import { cellAt, cellsBetween, layOut, stepFrom, type Box, type Flow, type Layout } from './layout';

/** What is on the screen is looked at again after so many pixels, and so much beyond it is there already. */
const STEP = 200;
const SPARE = 400;
/** Free room that stays beyond a cell that is brought into view. */
const MARGIN = 8;

/** How far it is scrolled. */
export interface Place {
  left: number;
  top: number;
}

/** What is done with the cells. `null` is the empty room between and below them. */
export interface Hands {
  /** Pressed on something that can be dragged. */
  press?: (index: number, event: PointerEvent) => void;
  click: (index: number | null, event: MouseEvent) => void;
  open?: (index: number) => void;
  openBeside?: (index: number) => void;
  /** `isByKey`: by the key for menus, and then it is for the cell that the keys are at. */
  menu?: (index: number | null, at: Point, isByKey: boolean) => void;
  /** A box is drawn. Without this there is none. */
  band?: (cells: number[], isAdding: boolean) => void;
  bandStart?: () => void;
  bandEnd?: () => void;
}

export interface ScrollerHandle {
  focus: () => void;
  /** Brings a cell into view. */
  show: (index: number) => void;
  goTo: (place: Place) => void;
  /** The cell that a key leads to, or `null` when the key means nothing here. */
  step: (index: number, key: string) => number | null;
  /** A point on a cell, or in the corner when it is not in view. In the window. */
  pointOn: (index: number) => Point;
}

interface ScrollerProps {
  className?: string;
  label: string;
  sections: readonly Section[];
  /** Has to stay the same function while nothing changes in it. A view that places its cells itself gives all of their places. */
  flowOf: (width: number, height: number) => Flow | Layout;
  renderCell: (index: number, box: Box) => ReactNode;
  hands: Hands;
  /** Above the cells; it stays at the top. */
  heads?: ReactNode;
  headHeight?: number;
  style?: CSSProperties;
  /** Kept up to date with where it is scrolled to. */
  kept?: MutableRefObject<Place>;
  activeCell?: string;
  /** Files can be dropped into this folder here. */
  drop?: string;
  isTarget?: boolean;
  isReachable?: boolean;
  onKey?: (event: KeyboardEvent<HTMLElement>) => void;
  /** In place of cells, when there are none. */
  children?: ReactNode;
}

/** The files of a view. Only those on the screen are in the page: a folder can have a hundred thousand. */
export const Scroller = forwardRef<ScrollerHandle, ScrollerProps>(function Scroller(
  { className = '', label, sections, flowOf, renderCell, hands, heads, headHeight = 0, style, kept, activeCell, drop, isTarget, isReachable = true, onKey, children },
  ref,
) {
  const box = useRef<HTMLDivElement>(null);
  const sheet = useRef<HTMLDivElement>(null);
  const mark = useRef<HTMLDivElement>(null);
  /** Asked for before it was known how large everything is. */
  const pending = useRef<{ index: number } | { place: Place } | null>(null);
  /** A drawn box ends with a click that is not meant. */
  const skipsClick = useRef(false);
  const [size, setSize] = useState({ width: 0, height: 0 });
  const [view, setView] = useState({ start: 0, end: 0 });
  const layout = useMemo(() => {
    const flow = flowOf(size.width, size.height);
    return 'blocks' in flow ? flow : layOut(sections, flow);
  }, [sections, flowOf, size]);
  const { isDown } = layout.flow;
  const isMeasured = size.width > 0;
  const now = useRef({ layout, headHeight, isMeasured });
  now.current = { layout, headHeight, isMeasured };

  const look = useCallback(() => {
    const element = box.current;
    if (!element) return;
    // In a tab that is not shown nothing has a size, and all stays as it was.
    if (!element.clientWidth || !element.clientHeight) return;
    const { clientWidth: width, clientHeight: height } = element;
    setSize((before) => (before.width === width && before.height === height ? before : { width, height }));
    const goesDown = now.current.layout.flow.isDown;
    const at = goesDown ? element.scrollTop : element.scrollLeft;
    const start = Math.floor(at / STEP) * STEP - SPARE;
    const end = Math.ceil((at + (goesDown ? height : width)) / STEP) * STEP + SPARE;
    setView((before) => (before.start === start && before.end === end ? before : { start, end }));
  }, []);

  const handle = useMemo<ScrollerHandle>(() => {
    const show = (index: number) => {
      const element = box.current;
      const { layout: current, headHeight: covered, isMeasured: isReady } = now.current;
      if (!element || !isReady) {
        pending.current = { index };
        return;
      }
      const cell = cellAt(current, index);
      if (!cell) return;
      if (current.flow.isDown) {
        const page = element.clientHeight - covered;
        // The heading of the group stays at the top, over the cells.
        const above = current.blocks.some((block) => block.label) ? current.flow.heading : 0;
        if (cell.top - above < element.scrollTop) element.scrollTop = index === 0 ? 0 : cell.top - above;
        else if (cell.top + cell.height + MARGIN > element.scrollTop + page) element.scrollTop = cell.top + cell.height + MARGIN - page;
      } else if (cell.left < element.scrollLeft) element.scrollLeft = cell.left - MARGIN;
      else if (cell.left + cell.width + MARGIN > element.scrollLeft + element.clientWidth) element.scrollLeft = cell.left + cell.width + MARGIN - element.clientWidth;
      // Before it is drawn, and not after an empty picture.
      look();
    };
    return {
      focus: () => box.current?.focus({ preventScroll: true }),
      show,
      goTo: (place) => {
        const element = box.current;
        if (!element || !now.current.isMeasured) {
          pending.current = { place };
          return;
        }
        pending.current = null;
        element.scrollLeft = place.left;
        element.scrollTop = place.top;
        look();
      },
      step: (index, key) => {
        const { layout: current, headHeight: covered } = now.current;
        const element = box.current;
        const page = !element ? 0 : current.flow.isDown ? element.clientHeight - covered : element.clientWidth;
        return stepFrom(current, index, key, page);
      },
      pointOn: (index) => {
        const view = box.current?.getBoundingClientRect();
        const inner = sheet.current?.getBoundingClientRect();
        const cell = cellAt(now.current.layout, index);
        if (!view || !inner) return { x: 0, y: 0 };
        const x = inner.left + (cell ? cell.left + 28 : 28);
        const y = inner.top + (cell ? cell.top + Math.min(cell.height / 2, 60) : 28);
        return { x: Math.min(Math.max(x, view.left + 12), view.right - 12), y: Math.min(Math.max(y, view.top + 12), view.bottom - 12) };
      },
    };
  }, [look]);
  useImperativeHandle(ref, () => handle, [handle]);

  useLayoutEffect(() => {
    look();
    const observer = new ResizeObserver(look);
    observer.observe(box.current!);
    return () => observer.disconnect();
  }, [look]);
  const before = useRef({ layout, sections, top: 0 });
  useLayoutEffect(() => {
    // Cells of a wall move when more is known of them: what is at the top of the screen stays there.
    const { layout: old, sections: oldSections, top } = before.current;
    const element = box.current!;
    if (layout !== old && layout.wall && old.wall && oldSections === sections && top > 0 && !pending.current) {
      const index = cellsBetween(old, top, top + 1)[0]?.from ?? -1;
      const [was, is] = [cellAt(old, index), cellAt(layout, index)];
      if (was && is && was.top !== is.top) element.scrollTop = top + is.top - was.top;
    }
    before.current = { layout, sections, top: element.scrollTop };
    look();
    const wanted = pending.current;
    if (!wanted || !isMeasured) return;
    pending.current = null;
    if ('index' in wanted) handle.show(wanted.index);
    else handle.goTo(wanted.place);
  }, [layout, sections, isMeasured, look, handle]);

  /** The cell that something happened on. */
  const indexOf = (target: EventTarget) => {
    const cell = target instanceof Element ? target.closest<HTMLElement>('[data-index]') : null;
    return cell && box.current?.contains(cell) ? Number(cell.dataset.index) : null;
  };
  const isOnScrollbar = ({ clientX, clientY }: PointerEvent) => {
    const { left, top } = box.current!.getBoundingClientRect();
    return clientX - left >= box.current!.clientWidth || clientY - top >= box.current!.clientHeight;
  };

  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    skipsClick.current = false;
    if (event.button !== 0 || isOnScrollbar(event)) return;
    const index = indexOf(event.target);
    if (index !== null && (event.target as Element).closest('[draggable="true"]')) return hands.press?.(index, event);
    const { band } = hands;
    if (!band || event.pointerType === 'touch') return;
    const isAdding = event.ctrlKey || event.metaKey || event.shiftKey;
    let hasBegun = false;
    drawBand(event.nativeEvent, {
      box: box.current!,
      sheet: sheet.current!,
      mark: mark.current!,
      headHeight,
      layout: () => now.current.layout,
      onChange: (cells) => {
        if (!hasBegun) hands.bandStart?.();
        hasBegun = true;
        band(cells, isAdding);
      },
      onEnd: () => {
        skipsClick.current = true;
        hands.bandEnd?.();
      },
    });
  };
  const onClick = (event: MouseEvent) => {
    if (skipsClick.current) {
      skipsClick.current = false;
      return;
    }
    hands.click(indexOf(event.target), event);
  };
  const onDoubleClick = (event: MouseEvent) => {
    const index = indexOf(event.target);
    if (index !== null && event.button === 0) hands.open?.(index);
  };
  const onContextMenu = (event: MouseEvent) => {
    event.preventDefault();
    // A Mac has no second button on some of its mice, and uses Control.
    const isByKey = event.button === 0 && !event.ctrlKey;
    hands.menu?.(isByKey ? null : indexOf(event.target), { x: event.clientX, y: event.clientY }, isByKey);
  };

  const shown = cellsBetween(layout, view.start, view.end);
  const cells: ReactNode[] = [];
  for (const { from, to } of shown) for (let index = from; index < to; index++) cells.push(renderCell(index, cellAt(layout, index)!));

  return (
    <div
      ref={box}
      className={`pane-scroll ${className}`}
      data-flow={isDown ? 'down' : 'sideways'}
      role="listbox"
      aria-label={label}
      aria-multiselectable={hands.band !== undefined || undefined}
      aria-activedescendant={activeCell}
      tabIndex={isReachable ? 0 : -1}
      data-drop={drop}
      data-target={isTarget || undefined}
      style={style}
      onScroll={() => {
        before.current.top = box.current!.scrollTop;
        if (kept) kept.current = { left: box.current!.scrollLeft, top: box.current!.scrollTop };
        look();
      }}
      onWheel={(event) => {
        // A wheel turns up and down, also where the files go on to the side.
        if (!isDown && !event.shiftKey && !event.ctrlKey && Math.abs(event.deltaY) > Math.abs(event.deltaX)) box.current!.scrollLeft += event.deltaY * (event.deltaMode === 1 ? 32 : 1);
      }}
      // Otherwise the middle button begins to scroll.
      onMouseDown={(event) => event.button === 1 && event.preventDefault()}
      onPointerDown={onPointerDown}
      onClick={onClick}
      onDoubleClick={onDoubleClick}
      onAuxClick={(event) => {
        const index = event.button === 1 ? indexOf(event.target) : null;
        if (index !== null) hands.openBeside?.(index);
      }}
      onContextMenu={onContextMenu}
      onKeyDown={onKey}
    >
      {heads}
      <div ref={sheet} className="pane-sheet" role="presentation" style={isDown ? { height: layout.length } : { width: layout.length }}>
        {cells}
        {shown.map(
          ({ block }) =>
            block.label && (
              <div key={block.key} className="pane-block" role="presentation" style={isDown ? { top: block.start, height: block.end - block.start } : { left: block.start, width: block.end - block.start }}>
                <div className="pane-heading" style={{ height: layout.flow.heading, top: isDown ? headHeight : undefined }}>
                  <span>{block.label}</span> <em>{block.count.toLocaleString('en-US')}</em>
                </div>
              </div>
            ),
        )}
        <div ref={mark} className="pane-band" hidden />
      </div>
      {children}
    </div>
  );
});
