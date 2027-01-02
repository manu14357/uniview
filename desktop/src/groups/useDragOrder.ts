import { useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';

/** Nearer to where it began it is a click. */
const DRAG_FROM = 5;

/** Rows that get another order when one is dragged up or down, or moved with Ctrl+Shift and the arrows. */
export function useDragOrder(count: number, onMove: (from: number, to: number) => void) {
  const list = useRef<HTMLUListElement>(null);
  const [drag, setDrag] = useState<{ from: number; to: number } | null>(null);
  const start = useRef<{ at: number; y: number } | null>(null);
  const wasDragged = useRef(false);

  /** The place that the moved one would have where the pointer is. */
  const placeAt = (y: number, from: number) => {
    const rows = [...(list.current?.children ?? [])].map((row) => row.getBoundingClientRect());
    const before = rows.filter(({ top, height }) => y > top + height / 2).length;
    return before > from ? before - 1 : before;
  };
  const end = (isDropped: boolean) => {
    start.current = null;
    if (!drag) return;
    setDrag(null);
    if (isDropped && drag.from !== drag.to) onMove(drag.from, drag.to);
  };
  return {
    list,
    /** For the row: the line shows where the moved one would go. */
    rowOf: (at: number) => ({
      'data-moving': drag?.from === at || undefined,
      'data-line': drag && drag.from !== drag.to && drag.to === at ? (drag.to < drag.from ? 'above' : 'below') : undefined,
    }),
    /** The end of a drag is no click. */
    isClick: () => {
      const isOne = !wasDragged.current;
      wasDragged.current = false;
      return isOne;
    },
    /** For the button in the row. */
    handlesOf: (at: number) => ({
      'aria-keyshortcuts': 'Control+Shift+ArrowUp Control+Shift+ArrowDown',
      onPointerDown: (event: PointerEvent) => {
        wasDragged.current = false;
        if (event.button === 0) start.current = { at, y: event.clientY };
      },
      onPointerMove: (event: PointerEvent) => {
        // It may have been let go elsewhere.
        if (event.buttons === 0) start.current = null;
        const from = start.current;
        if (!from || (!drag && Math.abs(event.clientY - from.y) < DRAG_FROM)) return;
        if (!drag) {
          event.currentTarget.setPointerCapture(event.pointerId);
          wasDragged.current = true;
        }
        setDrag({ from: from.at, to: placeAt(event.clientY, from.at) });
      },
      onPointerUp: () => end(true),
      onPointerCancel: () => end(false),
      onKeyDown: (event: KeyboardEvent) => {
        const by = event.key === 'ArrowUp' ? -1 : event.key === 'ArrowDown' ? 1 : 0;
        if (!by || !(event.ctrlKey || event.metaKey) || !event.shiftKey) return;
        event.preventDefault();
        if (at + by >= 0 && at + by < count) onMove(at, at + by);
      },
    }),
  };
}
