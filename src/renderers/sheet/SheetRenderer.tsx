import { useCallback, useEffect, useRef, useState } from 'react';
import { usePublishControls } from '../../core/controls';
import { useLatest } from '../../core/hooks';
import type { RendererProps } from '../../core/types';
import { ErrorPanel, LoadingPanel } from '../../ui/Panels';
import { columnName, MAX_COLS, MAX_ROWS, type SheetData, type SheetMeta, type SheetRequest, type SheetResponse } from './protocol';
import { SheetGrid, type CellRef } from './SheetGrid';

const clampZoom = (zoom: number) => Math.min(3, Math.max(0.5, zoom));

export default function SheetRenderer({ data, format, initialPage, onReady, onFail }: RendererProps) {
  const workerRef = useRef<Worker | null>(null);
  const [sheets, setSheets] = useState<SheetMeta[] | null>(null);
  const [active, setActive] = useState(0);
  const [loaded, setLoaded] = useState<Map<number, SheetData>>(new Map());
  const [sheetError, setSheetError] = useState<string | null>(null);
  const [zoom, setZoom] = useState(1);
  const [selected, setSelected] = useState<CellRef | null>(null);
  const requested = useRef(new Set<number>());
  const reported = useRef(false);
  const callbacks = useLatest({ onReady, onFail });

  useEffect(() => {
    const worker = new Worker(new URL('./sheet.worker.ts', import.meta.url), { type: 'module' });
    workerRef.current = worker;
    requested.current = new Set();
    let opened = false;
    const fail = (message: string) =>
      callbacks.current.onFail({
        code: 'PARSE_FAILED',
        message: `This spreadsheet could not be read: ${message}`,
        format,
      });
    worker.onmessage = (event: MessageEvent<SheetResponse>) => {
      const message = event.data;
      if (message.type === 'opened') {
        opened = true;
        if (message.sheets.length === 0) {
          fail('it contains no sheets.');
          return;
        }
        const wanted = Math.min(message.sheets.length, Math.max(1, initialPage)) - 1;
        const first = message.sheets[wanted].hidden ? Math.max(0, message.sheets.findIndex((s) => !s.hidden)) : wanted;
        setSheets(message.sheets);
        setActive(first);
      } else if (message.type === 'sheet') {
        setLoaded((prev) => new Map(prev).set(message.index, message.data));
      } else if (!opened) {
        fail(message.message);
      } else {
        setSheetError(message.message);
      }
    };
    worker.onerror = (event) => {
      event.preventDefault();
      fail(event.message || 'the spreadsheet engine stopped.');
    };
    const copy = data.slice(0);
    worker.postMessage({ type: 'open', data: copy, format } satisfies SheetRequest, [copy]);
    return () => {
      worker.terminate();
      workerRef.current = null;
    };
    // initialPage only applies to the first sheet shown.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [data, format, callbacks]);

  useEffect(() => {
    if (!sheets || loaded.has(active) || requested.current.has(active)) return;
    requested.current.add(active);
    setSheetError(null);
    workerRef.current?.postMessage({ type: 'sheet', index: active } satisfies SheetRequest);
  }, [sheets, active, loaded]);

  const sheet = loaded.get(active);
  useEffect(() => {
    if (!sheets || !sheet || reported.current) return;
    reported.current = true;
    callbacks.current.onReady({ pageCount: sheets.length, pages: sheets.map((s) => s.name) });
  }, [sheets, sheet, callbacks]);

  const goToSheet = useCallback(
    (index: number) => {
      if (!sheets) return;
      setActive(Math.min(sheets.length - 1, Math.max(0, index)));
      setSelected(null);
    },
    [sheets],
  );

  usePublishControls(
    sheets && sheet
      ? {
          zoom,
          zoomIn: () => setZoom((z) => clampZoom(z * 1.15)),
          zoomOut: () => setZoom((z) => clampZoom(z / 1.15)),
          fit: () => setZoom(1),
          fitLabel: 'Reset zoom',
          page: active + 1,
          pageCount: sheets.length,
          goToPage: (n: number) => goToSheet(n - 1),
          pageNoun: 'Sheet',
        }
      : {},
  );

  if (!sheets) return <LoadingPanel label="Reading spreadsheet…" />;

  const selectedText = selected && sheet ? (sheet.cells[selected.r]?.[selected.c] ?? '') : '';
  return (
    <div className="uv-sheet">
      <div className="uv-sheet-bar">
        <span className="uv-sheet-address">{selected ? `${columnName(selected.c)}${selected.r + 1}` : ''}</span>
        <span className="uv-sheet-value" title={selectedText}>
          {selectedText}
        </span>
        {sheet && (
          <span className="uv-muted uv-sheet-size">
            {sheet.rowCount.toLocaleString()} rows × {sheet.colCount.toLocaleString()} columns
            {sheet.truncated && ` (showing the first ${MAX_ROWS.toLocaleString()} rows and ${MAX_COLS} columns)`}
          </span>
        )}
      </div>
      <div className="uv-sheet-main">
        {sheetError ? (
          <ErrorPanel error={{ code: 'PARSE_FAILED', message: sheetError }} />
        ) : sheet ? (
          sheet.rowCount === 0 ? (
            <div className="uv-panel uv-muted">This sheet is empty.</div>
          ) : (
            <SheetGrid key={active} sheet={sheet} zoom={zoom} selected={selected} onSelect={setSelected} />
          )
        ) : (
          <LoadingPanel label={`Loading ${sheets[active]?.name ?? 'sheet'}…`} />
        )}
      </div>
      {sheets.length > 1 && (
        <div className="uv-statusbar">
          <div className="uv-tabs" role="tablist" aria-label="Sheets">
            {sheets.map((s, i) => (
              <button
                key={`${i}:${s.name}`}
                type="button"
                role="tab"
                aria-selected={i === active}
                className={`uv-tab${i === active ? ' uv-tab-active' : ''}${s.hidden ? ' uv-tab-hidden' : ''}`}
                onClick={() => goToSheet(i)}
                title={s.hidden ? `${s.name} (hidden sheet)` : s.name}
              >
                {s.name}
              </button>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
