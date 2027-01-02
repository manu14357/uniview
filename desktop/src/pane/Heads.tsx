import { useRef, type MouseEvent, type PointerEvent, type SyntheticEvent } from 'react';
import { sortedBy, sortedThenBy, thenOf } from '../state/order';
import type { Column, Settings } from '../state/settings';
import type { ChangeSettings } from '../props';
import type { Action, SortKey, ViewState } from '../types';
import { chosenWidth, COLUMNS, isDescending, LABELS, movedColumn, switchedColumn, templateOf } from './columns';
import type { ShowMenu } from './MenuButton';

/** So far a heading has to be pulled before it is moved and not clicked. */
const LEAST_PULL = 6;

interface HeadsProps {
  settings: Settings;
  onSettings: ChangeSettings;
  view: ViewState;
  onView: (change: Partial<ViewState>) => void;
  /** As wide as what stands in a column. */
  fit: (column: SortKey) => number;
  showMenu: ShowMenu;
}

const stop = (event: SyntheticEvent) => event.stopPropagation();
/** The keys stay with the files. */
const keepFocus = (event: SyntheticEvent) => {
  event.preventDefault();
  event.stopPropagation();
};

/** Follows the pointer until it is let go. `onEnd` gets `false` when the system took it away. */
function follow(event: PointerEvent<HTMLElement>, onMove: (by: number) => void, onEnd: (isKept: boolean) => void) {
  const element = event.currentTarget;
  const start = event.clientX;
  element.setPointerCapture(event.pointerId);
  const move = (moved: globalThis.PointerEvent) => onMove(moved.clientX - start);
  const end = (ended: globalThis.PointerEvent) => {
    element.removeEventListener('pointermove', move);
    element.removeEventListener('pointerup', end);
    element.removeEventListener('pointercancel', end);
    onEnd(ended.type === 'pointerup');
  };
  element.addEventListener('pointermove', move);
  element.addEventListener('pointerup', end);
  element.addEventListener('pointercancel', end);
}

/** The headings of the columns: a click sorts, with Shift as the second one, their edges change the widths, and they can be pulled to another place. */
export function Heads({ settings, onSettings, view, onView, fit, showMenu }: HeadsProps) {
  const { columns, columnWidths } = settings;
  const row = useRef<HTMLDivElement>(null);
  const line = useRef<HTMLSpanElement>(null);
  /** The pull ends with a click, which does not sort. */
  const wasPulled = useRef(false);

  const then = thenOf(view);
  const sortBy = (sort: SortKey, isSecond: boolean) => {
    if (wasPulled.current) wasPulled.current = false;
    else onView(isSecond ? sortedThenBy(view, sort) : sortedBy(view, sort));
  };
  const wayOf = (column: SortKey, isReversed: boolean) => (isDescending(column, isReversed) ? 'descending' : 'ascending');
  const setWidths = (change: Partial<Settings['columnWidths']>) => onSettings({ columnWidths: { ...columnWidths, ...change } });

  /** While an edge is pulled only the style of the page changes, and no row is drawn again. */
  const resize = (event: PointerEvent<HTMLElement>, column: SortKey) => {
    if (event.button !== 0) return;
    const scroll = row.current!.closest<HTMLElement>('.pane-scroll')!;
    const first = event.currentTarget.parentElement!.offsetWidth;
    let width = first;
    const set = (widths: Settings['columnWidths']) => {
      const { template, least } = templateOf(columns, widths);
      scroll.style.setProperty('--pane-columns', template);
      scroll.style.setProperty('--pane-least', `${least}px`);
    };
    follow(
      event,
      (by) => {
        width = chosenWidth(column, first + by);
        set({ ...columnWidths, [column]: width });
      },
      (isKept) => {
        if (isKept && width !== first) setWidths({ [column]: width });
        else set(columnWidths);
      },
    );
  };

  const pull = (event: PointerEvent<HTMLElement>, column: Column) => {
    wasPulled.current = false;
    if (event.button !== 0) return;
    const head = event.currentTarget.parentElement!;
    const others = [...row.current!.querySelectorAll<HTMLElement>('.pane-head[data-column]')].filter((other) => other !== head && other.dataset.column !== 'name');
    const centres = others.map((other) => other.offsetLeft + other.offsetWidth / 2);
    const own = head.offsetLeft + head.offsetWidth / 2;
    const at = columns.indexOf(column);
    let to = at;
    follow(
      event,
      (by) => {
        if (!wasPulled.current && Math.abs(by) < LEAST_PULL) return;
        wasPulled.current = true;
        to = centres.filter((centre) => centre < own + by).length;
        head.style.transform = `translateX(${by}px)`;
        head.dataset.pulled = 'true';
        const next = others[to];
        const last = others.at(-1);
        line.current!.hidden = to === at;
        line.current!.style.left = `${next ? next.offsetLeft - 6 : last ? last.offsetLeft + last.offsetWidth + 6 : 0}px`;
      },
      (isKept) => {
        head.style.transform = '';
        delete head.dataset.pulled;
        line.current!.hidden = true;
        if (isKept && wasPulled.current && to !== at) onSettings({ columns: movedColumn(columns, column, to) });
      },
    );
  };

  const onContextMenu = (event: MouseEvent) => {
    event.preventDefault();
    event.stopPropagation();
    const head = (event.target as Element).closest<HTMLElement>('.pane-head');
    const column = head?.dataset.column as SortKey | undefined;
    const at = columns.indexOf(column as Column);
    const actions: Action[] = COLUMNS.map((one) => ({ id: `column-${one}`, label: LABELS[one], isOn: columns.includes(one), run: () => onSettings({ columns: switchedColumn(columns, one) }) }));
    if (column) {
      actions.push({ id: 'fit-column', label: `Fit the width of “${LABELS[column]}”`, startsGroup: true, run: () => setWidths({ [column]: fit(column) }) });
      if (at > 0) actions.push({ id: 'column-left', label: 'Move to the left', run: () => onSettings({ columns: movedColumn(columns, column as Column, at - 1) }) });
      if (at >= 0 && at < columns.length - 1) actions.push({ id: 'column-right', label: 'Move to the right', run: () => onSettings({ columns: movedColumn(columns, column as Column, at + 1) }) });
    }
    actions.push({
      id: 'fit-columns',
      label: 'Fit all widths',
      startsGroup: !column,
      run: () => setWidths(Object.fromEntries((['name', ...columns] as SortKey[]).map((one) => [one, fit(one)])) as Partial<Settings['columnWidths']>),
    });
    // With a key it comes from the heading that has the focus.
    const corner = event.button === 0 && !event.ctrlKey ? head?.getBoundingClientRect() : undefined;
    showMenu(corner ? { x: corner.left, y: corner.bottom } : { x: event.clientX, y: event.clientY }, actions);
  };

  return (
    <div ref={row} className="heads pane-heads" onPointerDown={stop} onMouseDown={keepFocus} onClick={stop} onDoubleClick={stop} onKeyDown={stop} onContextMenu={onContextMenu}>
      {(['name', ...columns] as SortKey[]).map((column) => (
        <span key={column} className="pane-head" data-column={column}>
          <button
            type="button"
            aria-sort={view.sort === column ? wayOf(column, view.isReversed) : undefined}
            data-second={then?.sort === column ? wayOf(column, then.isReversed) : undefined}
            title={then?.sort === column ? `Second in the order, ${wayOf(column, then.isReversed)}. A click with Shift turns it around.` : `Sort by ${LABELS[column].toLowerCase()}. With Shift it is the second in the order.`}
            onPointerDown={column === 'name' ? () => (wasPulled.current = false) : (event) => pull(event, column)}
            onClick={(event) => sortBy(column, event.shiftKey)}
          >
            {LABELS[column]}
          </button>
          <span className="pane-edge" role="separator" aria-orientation="vertical" title="Pull to change the width, double click to fit it" onPointerDown={(event) => resize(event, column)} onDoubleClick={() => setWidths({ [column]: fit(column) })} />
        </span>
      ))}
      <span ref={line} className="pane-head-line" hidden />
    </div>
  );
}
