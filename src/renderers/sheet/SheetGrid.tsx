import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type MouseEvent } from 'react';
import { useElementSize } from '../../core/hooks';
import { columnName, indexAt, prefixSums, type SheetData } from './protocol';

export interface CellRef {
  r: number;
  c: number;
}

interface SheetGridProps {
  sheet: SheetData;
  zoom: number;
  selected: CellRef | null;
  onSelect: (cell: CellRef) => void;
}

const HEADER_HEIGHT = 24;
const OVERSCAN_PX = 200;
const CELL_PADDING = 12;
/** Furthest an overflowing text may run, in columns. */
const MAX_OVERFLOW_COLS = 40;

let measureContext: CanvasRenderingContext2D | null | undefined;
/** Width of `text` in `font`, or an estimate when canvas is unavailable. */
function textWidth(text: string, font: string): number {
  if (measureContext === undefined) measureContext = document.createElement('canvas').getContext('2d');
  if (!measureContext) return text.length * 7;
  measureContext.font = font;
  return measureContext.measureText(text).width;
}

/** A virtualised spreadsheet grid: only the cells in view are in the DOM. */
export function SheetGrid({ sheet, zoom, selected, onSelect }: SheetGridProps) {
  const [scrollRef, size] = useElementSize<HTMLDivElement>();
  const [scroll, setScroll] = useState({ top: 0, left: 0 });
  const frame = useRef(0);

  const cols = useMemo(() => prefixSums(sheet.colWidths.map((w) => w * zoom)), [sheet, zoom]);
  const rows = useMemo(() => prefixSums(sheet.rowHeights.map((h) => h * zoom)), [sheet, zoom]);
  const links = useMemo(() => new Map(sheet.links.map((l) => [l.r * sheet.colCount + l.c, l.url])), [sheet]);
  const rowHeaderWidth = Math.round(Math.max(44, String(sheet.rowCount).length * 8 + 18) * zoom);
  const headerHeight = Math.round(HEADER_HEIGHT * zoom);
  const totalWidth = cols[cols.length - 1];
  const totalHeight = rows[rows.length - 1];

  useEffect(() => () => cancelAnimationFrame(frame.current), []);
  const onScroll = () => {
    if (frame.current) return;
    frame.current = requestAnimationFrame(() => {
      frame.current = 0;
      const el = scrollRef.current;
      if (el) setScroll({ top: el.scrollTop, left: el.scrollLeft });
    });
  };

  const hasCells = sheet.rowCount > 0 && sheet.colCount > 0;
  const r0 = hasCells ? indexAt(rows, Math.max(0, scroll.top - OVERSCAN_PX)) : 0;
  const r1 = hasCells ? indexAt(rows, scroll.top + size.height + OVERSCAN_PX) : -1;
  const c0 = hasCells ? indexAt(cols, Math.max(0, scroll.left - OVERSCAN_PX)) : 0;
  const c1 = hasCells ? indexAt(cols, scroll.left + size.width + OVERSCAN_PX) : -1;

  const merges = sheet.merges.filter((m) => m.r1 >= r0 && m.r0 <= r1 && m.c1 >= c0 && m.c0 <= c1);
  const mergeAt = (r: number, c: number) => merges.find((m) => r >= m.r0 && r <= m.r1 && c >= m.c0 && c <= m.c1);

  const fontSize = 13 * zoom;
  const font = `${fontSize}px ${scrollRef.current ? getComputedStyle(scrollRef.current).fontFamily : 'sans-serif'}`;
  const isEmpty = (r: number, c: number) => !sheet.cells[r]?.[c] && !links.has(r * sheet.colCount + c) && !mergeAt(r, c);

  const cells = [];
  const drawn = new Set<number>();
  for (let r = r0; r <= r1; r++) {
    if (sheet.rowHeights[r] === 0) continue;
    const texts = sheet.cells[r];
    const numeric = sheet.numeric[r];
    // Text runs on over empty neighbours, as in Excel; the cells it covers are not drawn.
    let coveredTo = -1;
    for (let c = c0; c <= c1; c++) {
      if (sheet.colWidths[c] === 0 || c <= coveredTo) continue;
      let rr = r;
      let cc = c;
      let width = cols[c + 1] - cols[c];
      let height = rows[r + 1] - rows[r];
      const merge = mergeAt(r, c);
      if (merge) {
        const key = merge.r0 * sheet.colCount + merge.c0;
        if (drawn.has(key)) continue;
        drawn.add(key);
        rr = merge.r0;
        cc = merge.c0;
        width = cols[merge.c1 + 1] - cols[merge.c0];
        height = rows[merge.r1 + 1] - rows[merge.r0];
      }
      const text = (rr === r ? texts : sheet.cells[rr])?.[cc] ?? '';
      const isNumber = (rr === r ? numeric : sheet.numeric[rr])?.includes(cc) ?? false;
      const url = links.get(rr * sheet.colCount + cc);
      if (!merge && !isNumber && !url && text && text.length * fontSize > width - CELL_PADDING) {
        const needed = textWidth(text, font) + CELL_PADDING;
        let end = cc;
        while (width < needed && end + 1 < sheet.colCount && end - cc < MAX_OVERFLOW_COLS && isEmpty(r, end + 1)) {
          end++;
          width += cols[end + 1] - cols[end];
        }
        coveredTo = end;
      }
      cells.push(
        <div
          key={`${rr}:${cc}`}
          className={`uv-cell${isNumber ? ' uv-cell-num' : ''}${merge ? ' uv-cell-merged' : ''}`}
          data-cell={`${rr}:${cc}`}
          style={{ left: cols[cc], top: rows[rr], width, height }}
          title={text.length > 24 ? text : undefined}
        >
          {url ? (
            <a href={url} target="_blank" rel="noopener noreferrer">
              {text || url}
            </a>
          ) : (
            text
          )}
        </div>,
      );
    }
  }

  const columnHeaders = [];
  for (let c = c0; c <= c1; c++) {
    if (sheet.colWidths[c] === 0) continue;
    columnHeaders.push(
      <div
        key={c}
        className={`uv-grid-head${selected?.c === c ? ' uv-grid-head-active' : ''}`}
        style={{ left: rowHeaderWidth + cols[c], width: cols[c + 1] - cols[c] }}
      >
        {columnName(c)}
      </div>,
    );
  }
  const rowHeaders = [];
  for (let r = r0; r <= r1; r++) {
    if (sheet.rowHeights[r] === 0) continue;
    rowHeaders.push(
      <div
        key={r}
        className={`uv-grid-head${selected?.r === r ? ' uv-grid-head-active' : ''}`}
        style={{ top: rows[r], height: rows[r + 1] - rows[r] }}
      >
        {r + 1}
      </div>,
    );
  }

  const select = (event: MouseEvent<HTMLDivElement>) => {
    const target = (event.target as HTMLElement).closest<HTMLElement>('[data-cell]');
    if (!target || (event.target as HTMLElement).closest('a')) return;
    const [r, c] = target.dataset.cell!.split(':').map(Number);
    onSelect({ r, c });
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const moves: Record<string, [number, number]> = {
      ArrowUp: [-1, 0],
      ArrowDown: [1, 0],
      ArrowLeft: [0, -1],
      ArrowRight: [0, 1],
      Tab: [0, event.shiftKey ? -1 : 1],
      Enter: [event.shiftKey ? -1 : 1, 0],
    };
    const move = moves[event.key];
    if (!move || !hasCells) return;
    event.preventDefault();
    const current = selected ?? { r: 0, c: 0 };
    const next = {
      r: Math.min(sheet.rowCount - 1, Math.max(0, current.r + (selected ? move[0] : 0))),
      c: Math.min(sheet.colCount - 1, Math.max(0, current.c + (selected ? move[1] : 0))),
    };
    onSelect(next);
    const el = scrollRef.current;
    if (!el) return;
    const viewW = el.clientWidth - rowHeaderWidth;
    const viewH = el.clientHeight - headerHeight;
    if (rows[next.r] < el.scrollTop) el.scrollTop = rows[next.r];
    else if (rows[next.r + 1] > el.scrollTop + viewH) el.scrollTop = rows[next.r + 1] - viewH;
    if (cols[next.c] < el.scrollLeft) el.scrollLeft = cols[next.c];
    else if (cols[next.c + 1] > el.scrollLeft + viewW) el.scrollLeft = cols[next.c + 1] - viewW;
  };

  const selectedMerge = selected && sheet.merges.find((m) => m.r0 === selected.r && m.c0 === selected.c);
  return (
    <div
      ref={scrollRef}
      className="uv-grid"
      onScroll={onScroll}
      onKeyDown={onKeyDown}
      tabIndex={0}
      role="grid"
      aria-rowcount={sheet.rowCount}
      aria-colcount={sheet.colCount}
      style={{ fontSize: 13 * zoom }}
    >
      <div className="uv-grid-sizer" style={{ width: rowHeaderWidth + totalWidth, height: headerHeight + totalHeight }}>
        <div className="uv-grid-colhead" style={{ height: headerHeight, width: rowHeaderWidth + totalWidth }}>
          <div className="uv-grid-corner" style={{ width: rowHeaderWidth, height: headerHeight }} />
          {columnHeaders}
        </div>
        <div className="uv-grid-rowhead" style={{ width: rowHeaderWidth, height: totalHeight }}>
          {rowHeaders}
        </div>
        <div className="uv-grid-cells" style={{ left: rowHeaderWidth, top: headerHeight }} onClick={select}>
          {cells}
          {selected && selected.r < sheet.rowCount && selected.c < sheet.colCount && (
            <div
              className="uv-cell-selection"
              style={{
                left: cols[selected.c],
                top: rows[selected.r],
                width: cols[(selectedMerge?.c1 ?? selected.c) + 1] - cols[selected.c],
                height: rows[(selectedMerge?.r1 ?? selected.r) + 1] - rows[selected.r],
              }}
            />
          )}
        </div>
      </div>
    </div>
  );
}
