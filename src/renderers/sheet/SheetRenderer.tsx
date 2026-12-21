import { useCallback, useEffect, useRef, useState } from 'react';
import { usePublishControls } from '../../core/controls';
import { useLatest } from '../../core/hooks';
import type { RendererProps } from '../../core/types';
import { ErrorPanel, LoadingPanel } from '../../ui/Panels';
import { EngineError } from '../shared/engineHost';
import { PasswordForm } from '../shared/PasswordForm';
import { copyText } from './clipboard';
import { GridView } from './GridView';
import type { CellLook, CellRange, SheetHead, SheetInfo, SheetPage, TileData } from './protocol';
import { addressOf, type Selection } from './selection';
import { type SheetFile, takeSheetRead, windowSize } from './sheetClient';

const clampZoom = (zoom: number) => Math.min(4, Math.max(0.25, zoom));

interface Book {
  file: SheetFile;
  sheets: SheetInfo[];
  /** The looks of cells, which all sheets share. */
  looks: CellLook[];
}

export default function SheetRenderer({ data, large, format, theme, initialPage, onReady, onFail }: RendererProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<GridView | null>(null);
  const bookRef = useRef<Book | null>(null);
  /** The sheet that is shown, or on its way; counts up so that an old answer is known as such. */
  const current = useRef({ index: 0, turn: 0 });
  const [sheets, setSheets] = useState<SheetInfo[] | null>(null);
  const [active, setActive] = useState(0);
  const [head, setHead] = useState<SheetHead | null>(null);
  const [sheetError, setSheetError] = useState<string | null>(null);
  const [password, setPassword] = useState<string>();
  const [prompt, setPrompt] = useState<'ask' | 'wrong' | null>(null);
  const [zoom, setZoom] = useState(1);
  const [address, setAddress] = useState('');
  const [value, setValue] = useState('');
  const callbacks = useLatest({ onReady, onFail });

  /** Show a sheet, and read the rest of it while the page has nothing else to ask. */
  const show = useCallback((page: SheetPage, tiles: TileData[]) => {
    const book = bookRef.current!;
    const turn = ++current.current.turn;
    current.current.index = book.file.index = page.index;
    setActive(page.index);
    setHead(page.head);
    setSheetError(null);
    viewRef.current?.show(page, tiles, page.head.complete ? Infinity : page.head.rows, book.looks);
    if (page.head.complete) return;
    const readOn = async () => {
      for (;;) {
        const more = await book.file.call('more', () => [page.index], { priority: -1 });
        if (current.current.turn !== turn || bookRef.current !== book) return;
        viewRef.current?.grow(more.read, more.page);
        if (!more.page) continue;
        setHead(more.page.head);
        return;
      }
    };
    readOn().catch((error: Error) => current.current.turn === turn && setSheetError(error.message));
  }, []);

  const goToSheet = useCallback(
    async (index: number, range?: CellRange) => {
      const book = bookRef.current;
      if (!book?.sheets[index]) return;
      if (index !== current.current.index) {
        const turn = ++current.current.turn;
        setActive(index);
        try {
          const opened = await book.file.call('sheet', () => [index, book.looks.length, windowSize()], { priority: 1 });
          if (current.current.turn !== turn || bookRef.current !== book) return;
          setSheets(opened.sheets);
          show(opened.page, opened.tiles);
        } catch (error) {
          if (current.current.turn === turn) setSheetError((error as Error).message);
          return;
        }
      }
      if (range) viewRef.current?.select(range);
    },
    [show],
  );

  const onSelect = useCallback((selection: Selection | null, maxRows: number) => {
    const book = bookRef.current;
    setAddress(selection ? addressOf(selection, maxRows) : '');
    if (!selection || !book) {
      setValue('');
      return;
    }
    const { index, turn } = current.current;
    const { r0, c0 } = selection.active;
    const cell = book.file.call('cell', () => [index, r0, c0], { priority: 2 });
    cell.then((text) => current.current.turn === turn && setValue(text)).catch(() => setValue(''));
  }, []);

  useEffect(() => {
    let isGone = false;
    const index = () => current.current.index;
    const file = () => bookRef.current!.file;
    const view = new GridView(hostRef.current!, {
      tiles: (places, known) => file().call('tiles', () => [index(), places, known], { priority: 1 }),
      drawings: (wanted) => file().call('drawings', () => [index(), wanted]),
      picture: (number) => file().call('picture', () => [number]),
      cell: (row, col) => file().call('cell', () => [index(), row, col]),
      onSelect,
      onCopy: (range) => void copyText(file().call('copy', () => [index(), range], { priority: 2 })),
      onLink: ({ url, place }) => {
        if (url) window.open(url, '_blank', 'noopener,noreferrer');
        else if (place) {
          void file().call('place', () => [place, index()]).then((found) => {
            if (found?.length) void goToSheet(found[0], { r0: found[1], c0: found[2], r1: found[3], c1: found[4] });
          });
        }
      },
      onZoom: (factor) => setZoom((z) => clampZoom(z * factor)),
    });
    viewRef.current = view;
    const opening = takeSheetRead(data, format, initialPage, password, large);
    opening.file.then(
      (file) => {
        if (isGone) return;
        const { opened } = file;
        const book: Book = { file, sheets: opened.sheets, looks: [] };
        bookRef.current = book;
        file.onReopen = () => {
          book.looks = [];
          view.renew(book.looks);
        };
        setPrompt(null);
        setSheets(opened.sheets);
        show(opened.page, opened.tiles);
        callbacks.current.onReady({ pageCount: opened.sheets.length, pages: opened.sheets.map((s) => s.name) });
      },
      (error: Error) => {
        if (isGone) return;
        if (error instanceof EngineError && error.code === 'password') {
          setPrompt(password === undefined ? 'ask' : 'wrong');
          return;
        }
        callbacks.current.onFail({
          code: 'PARSE_FAILED',
          message: error.message || 'This spreadsheet could not be read.',
          format,
          cause: error,
        });
      },
    );
    return () => {
      isGone = true;
      view.destroy();
      viewRef.current = null;
      bookRef.current = null;
      opening.drop();
    };
    // initialPage only applies to the first sheet shown.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [data, large, format, password, callbacks, goToSheet, onSelect, show]);

  useEffect(() => viewRef.current?.setZoom(zoom), [zoom]);
  useEffect(() => viewRef.current?.refreshTheme(), [theme]);

  usePublishControls(
    sheets
      ? {
          zoom,
          zoomIn: () => setZoom((z) => clampZoom(z * 1.15)),
          zoomOut: () => setZoom((z) => clampZoom(z / 1.15)),
          fit: () => setZoom(1),
          fitLabel: 'Reset zoom',
          page: active + 1,
          pageCount: sheets.length,
          goToPage: (n: number) => void goToSheet(n - 1),
          pageNoun: 'Sheet',
        }
      : {},
  );

  return (
    <div className="uv-sheet">
      <div className="uv-sheet-bar">
        <span className="uv-sheet-address">{address}</span>
        <span className="uv-sheet-value" title={value}>
          {value}
        </span>
        {head && (
          <span className="uv-muted uv-sheet-size">
            {head.complete ? '' : 'Reading… '}
            {head.rows.toLocaleString()} rows × {head.cols.toLocaleString()} columns
          </span>
        )}
      </div>
      <div className="uv-sheet-main">
        <div className="uv-sheet-host" ref={hostRef} />
        {prompt ? (
          <PasswordForm title="This spreadsheet is password protected" wrong={prompt === 'wrong'} onSubmit={setPassword} />
        ) : (
          !sheets && <LoadingPanel label="Reading spreadsheet…" />
        )}
        {sheetError && <ErrorPanel error={{ code: 'PARSE_FAILED', message: sheetError }} />}
      </div>
      {sheets && sheets.length > 1 && <SheetTabs sheets={sheets} active={active} onPick={(index) => void goToSheet(index)} />}
    </div>
  );
}

interface TabsProps {
  sheets: SheetInfo[];
  active: number;
  onPick: (index: number) => void;
}

function SheetTabs({ sheets, active, onPick }: TabsProps) {
  const activeRef = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    activeRef.current?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  }, [active]);
  return (
    <div className="uv-statusbar">
      <div className="uv-tabs" role="tablist" aria-label="Sheets">
        {sheets.map((sheet, i) => (
          <button
            key={`${i}:${sheet.name}`}
            ref={i === active ? activeRef : undefined}
            type="button"
            role="tab"
            aria-selected={i === active}
            className={`uv-tab${i === active ? ' uv-tab-active' : ''}${sheet.hidden ? ' uv-tab-hidden' : ''}`}
            style={sheet.tab ? { boxShadow: `inset 0 -3px ${sheet.tab}` } : undefined}
            onClick={() => onPick(i)}
            title={sheet.hidden ? `${sheet.name} (hidden sheet)` : sheet.name}
          >
            {sheet.name}
          </button>
        ))}
      </div>
    </div>
  );
}
