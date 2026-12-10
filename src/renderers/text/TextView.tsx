import { memo, useCallback, useDeferredValue, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import type { ViewerControls } from '../../core/controls';
import { useElementSize } from '../../core/hooks';
import { ChevronLeftIcon, ChevronRightIcon, SearchIcon, WrapIcon } from '../../ui/icons';
import { ToolButton } from '../../ui/Toolbar';
import { splitLines } from '../../utils/text';

const LINE_HEIGHT = 20;
const FONT_SIZE = 13;
/** Longer lines are cut on screen so a minified file cannot stall the page. */
const MAX_LINE = 20_000;
/** Wrapped lines have variable heights, so wrap mode is offered up to this many lines. */
const MAX_WRAP_LINES = 100_000;
const CHUNK = 200;
const MAX_MATCHES = 100_000;

function highlight(line: string, query: string, active: boolean): ReactNode {
  if (!query) return line;
  const lower = line.toLowerCase();
  const parts: ReactNode[] = [];
  let from = 0;
  for (let at = lower.indexOf(query); at !== -1; at = lower.indexOf(query, at + query.length)) {
    if (at > from) parts.push(line.slice(from, at));
    parts.push(
      <mark key={at} className={active ? 'uv-mark uv-mark-active' : 'uv-mark'}>
        {line.slice(at, at + query.length)}
      </mark>,
    );
    from = at + query.length;
  }
  if (from < line.length) parts.push(line.slice(from));
  return parts;
}

function Line({ text, query, active }: { text: string; query: string; active: boolean }) {
  const cut = text.length > MAX_LINE;
  const shown = cut ? text.slice(0, MAX_LINE) : text;
  return (
    <>
      {highlight(shown, query, active)}
      {cut && <span className="uv-muted"> … {(text.length - MAX_LINE).toLocaleString()} more characters</span>}
      {'\n'}
    </>
  );
}

interface BodyProps {
  lines: string[];
  wrap: boolean;
  zoom: number;
  query: string;
  activeLine: number;
  gutter: number;
}

/** Fixed-height lines: only the lines in view are in the DOM. */
const VirtualLines = memo(function VirtualLines({ lines, zoom, query, activeLine, gutter }: Omit<BodyProps, 'wrap'>) {
  const [scrollRef, size] = useElementSize<HTMLDivElement>();
  const [top, setTop] = useState(0);
  const lineHeight = LINE_HEIGHT * zoom;
  const maxLength = useMemo(() => lines.reduce((m, l) => Math.max(m, Math.min(l.length, MAX_LINE + 40)), 0), [lines]);

  useEffect(() => {
    const el = scrollRef.current;
    if (!el || activeLine < 0) return;
    const y = activeLine * lineHeight;
    if (y < el.scrollTop || y > el.scrollTop + el.clientHeight - lineHeight) {
      el.scrollTop = y - el.clientHeight / 3;
    }
  }, [activeLine, lineHeight, scrollRef]);

  const first = Math.max(0, Math.floor(top / lineHeight) - 20);
  const last = Math.min(lines.length, Math.ceil((top + size.height) / lineHeight) + 20);
  const rows = [];
  for (let i = first; i < last; i++) {
    rows.push(
      <div key={i} className="uv-line" style={{ top: i * lineHeight, height: lineHeight }}>
        <span className="uv-line-no" style={{ width: `${gutter}ch` }}>
          {i + 1}
        </span>
        <span className="uv-line-text">
          <Line text={lines[i]} query={query} active={i === activeLine} />
        </span>
      </div>,
    );
  }
  return (
    <div
      ref={scrollRef}
      className="uv-text-scroll"
      tabIndex={0}
      onScroll={(e) => setTop(e.currentTarget.scrollTop)}
      style={{ fontSize: FONT_SIZE * zoom, lineHeight: `${lineHeight}px` }}
    >
      <div
        className="uv-text-sizer"
        style={{ height: lines.length * lineHeight + 16, minWidth: `calc(${gutter + maxLength + 4}ch + 32px)` }}
      >
        {rows}
      </div>
    </div>
  );
});

/** Wrapped lines, rendered in chunks the browser skips while they are off screen. */
const WrappedLines = memo(function WrappedLines({ lines, zoom, query, activeLine, gutter }: Omit<BodyProps, 'wrap'>) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (activeLine < 0) return;
    ref.current?.querySelector(`[data-line="${activeLine}"]`)?.scrollIntoView({ block: 'center' });
  }, [activeLine]);
  const chunks = [];
  for (let start = 0; start < lines.length; start += CHUNK) {
    const end = Math.min(lines.length, start + CHUNK);
    const rows = [];
    for (let i = start; i < end; i++) {
      rows.push(
        <div key={i} className="uv-wline" data-line={i}>
          <span className="uv-line-no" style={{ width: `${gutter}ch` }}>
            {i + 1}
          </span>
          <span className="uv-line-text">
            <Line text={lines[i]} query={query} active={i === activeLine} />
          </span>
        </div>,
      );
    }
    chunks.push(
      <div
        key={start}
        className="uv-text-chunk"
        style={{ containIntrinsicSize: `auto ${(end - start) * LINE_HEIGHT * zoom}px` }}
      >
        {rows}
      </div>,
    );
  }
  return (
    <div
      ref={ref}
      className="uv-text-scroll uv-text-wrap"
      tabIndex={0}
      style={{ fontSize: FONT_SIZE * zoom, lineHeight: `${LINE_HEIGHT * zoom}px` }}
    >
      {chunks}
    </div>
  );
});

export interface TextViewer {
  element: ReactNode;
  controls: ViewerControls;
}

/**
 * Line-numbered text with search, wrapping and zoom. Returns the view and the
 * toolbar controls, so a renderer can add its own tools.
 */
export function useTextViewer(text: string, options: { defaultWrap: boolean; extraTools?: ReactNode }): TextViewer {
  const lines = useMemo(() => splitLines(text), [text]);
  const canWrap = lines.length <= MAX_WRAP_LINES;
  const [wrap, setWrap] = useState(options.defaultWrap);
  const [zoom, setZoom] = useState(1);
  const [queryInput, setQueryInput] = useState('');
  const query = useDeferredValue(queryInput.trim().toLowerCase());
  const [matchIndex, setMatchIndex] = useState(0);
  const searchRef = useRef<HTMLInputElement>(null);

  const matches = useMemo(() => {
    if (!query) return [];
    const found: number[] = [];
    for (let i = 0; i < lines.length && found.length < MAX_MATCHES; i++) {
      if (lines[i].toLowerCase().includes(query)) found.push(i);
    }
    return found;
  }, [lines, query]);
  useEffect(() => setMatchIndex(0), [matches]);

  const step = useCallback(
    (delta: number) => {
      if (matches.length) setMatchIndex((i) => (i + delta + matches.length) % matches.length);
    },
    [matches.length],
  );

  const activeLine = matches.length ? matches[matchIndex] : -1;
  const gutter = String(lines.length).length + 1;
  const bodyProps = { lines, zoom, query, activeLine, gutter };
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
        {query && (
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
