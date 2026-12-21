import { useCallback, useDeferredValue, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import type { ViewerControls } from '../../core/controls';
import { ChevronLeftIcon, ChevronRightIcon, SearchIcon, WrapIcon } from '../../ui/icons';
import { ToolButton } from '../../ui/Toolbar';
import { findRows, searchPattern, splitRows } from './rows';
import { VirtualLines } from './VirtualLines';
import { WrappedLines } from './WrappedLines';

/** Wrapped text is as high as it needs to be; with more of it browsers reach their highest element. */
const MAX_WRAP_ROWS = 500_000;
const MAX_MATCHES = 100_000;

export interface TextViewer {
  element: ReactNode;
  controls: ViewerControls;
}

/**
 * Line-numbered text with search, wrapping and zoom. Returns the view and the
 * toolbar controls, so a renderer can add its own tools. A large text may come
 * in parts.
 */
export function useTextViewer(text: string | readonly string[], options: { defaultWrap: boolean; extraTools?: ReactNode }): TextViewer {
  const rows = useMemo(() => splitRows(text), [text]);
  const canWrap = rows.rows.length <= MAX_WRAP_ROWS;
  const [wrap, setWrap] = useState(options.defaultWrap);
  const [zoom, setZoom] = useState(1);
  const [queryInput, setQueryInput] = useState('');
  const query = useDeferredValue(queryInput);
  const pattern = useMemo(() => searchPattern(query), [query]);
  const [matchIndex, setMatchIndex] = useState(0);
  const searchRef = useRef<HTMLInputElement>(null);

  const matches = useMemo(() => findRows(rows.rows, pattern, MAX_MATCHES, rows.lineOf), [rows, pattern]);
  useEffect(() => setMatchIndex(0), [matches]);

  const step = useCallback(
    (delta: number) => {
      if (matches.length) setMatchIndex((i) => (i + delta + matches.length) % matches.length);
    },
    [matches.length],
  );

  const activeRow = matches[matchIndex] ?? -1;
  const gutter = String(rows.lineCount).length + 1;
  const bodyProps = { text: rows, zoom, pattern, activeRow, gutter };
  const wrapped = wrap && canWrap;

  const element = (
    <div
      className="uv-text"
      onKeyDown={(event) => {
        if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'f') {
          event.preventDefault();
          searchRef.current?.focus();
          searchRef.current?.select();
        }
      }}
    >
      {wrapped ? <WrappedLines {...bodyProps} /> : <VirtualLines {...bodyProps} />}
    </div>
  );

  const tools = (
    <>
      {options.extraTools}
      <label className="uv-search uv-search-inline">
        <SearchIcon />
        <input
          ref={searchRef}
          type="search"
          placeholder="Find"
          aria-label="Find in text"
          value={queryInput}
          onChange={(e) => setQueryInput(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') {
              e.preventDefault();
              step(e.shiftKey ? -1 : 1);
            } else if (e.key === 'Escape') {
              setQueryInput('');
            }
          }}
        />
        {pattern && (
          <span className="uv-search-count">
            {matches.length ? `${matchIndex + 1}/${matches.length.toLocaleString()}` : '0/0'}
          </span>
        )}
      </label>
      <ToolButton label="Previous match" onClick={() => step(-1)} disabled={!matches.length}>
        <ChevronLeftIcon />
      </ToolButton>
      <ToolButton label="Next match" onClick={() => step(1)} disabled={!matches.length}>
        <ChevronRightIcon />
      </ToolButton>
      <ToolButton
        label={canWrap ? (wrapped ? 'Turn off line wrap' : 'Wrap long lines') : 'Too many lines to wrap'}
        active={wrapped}
        disabled={!canWrap}
        onClick={() => setWrap((w) => !w)}
      >
        <WrapIcon />
      </ToolButton>
    </>
  );

  return {
    element,
    controls: {
      zoom,
      zoomIn: () => setZoom((z) => Math.min(3, z * 1.1)),
      zoomOut: () => setZoom((z) => Math.max(0.6, z / 1.1)),
      fit: () => setZoom(1),
      fitLabel: 'Reset text size',
      tools,
    },
  };
}
