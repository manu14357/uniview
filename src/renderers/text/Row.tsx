import type { ReactNode } from 'react';
import { goesOn, rowLabel, type TextRows } from './rows';

export interface RowsProps {
  text: TextRows;
  zoom: number;
  pattern: RegExp | null;
  /** Row of the match the reader is at, or -1. */
  activeRow: number;
  /** Width of the line numbers in characters. */
  gutter: number;
}

export const LINE_HEIGHT = 20;
export const FONT_SIZE = 13;

function highlight(row: string, pattern: RegExp, active: boolean): ReactNode {
  const parts: ReactNode[] = [];
  let from = 0;
  for (const match of row.matchAll(pattern)) {
    const at = match.index;
    if (at > from) parts.push(row.slice(from, at));
    from = at + match[0].length;
    parts.push(
      <mark key={at} className={active ? 'uv-mark uv-mark-active' : 'uv-mark'}>
        {match[0]}
      </mark>,
    );
  }
  if (from < row.length) parts.push(row.slice(from));
  return parts;
}

/** Line number and text of a row. */
export function RowContent({ text, row, pattern, active, gutter }: Omit<RowsProps, 'zoom' | 'activeRow'> & { row: number; active: boolean }) {
  return (
    <>
      <span className="uv-line-no" style={{ width: `${gutter}ch` }}>
        {rowLabel(text, row)}
      </span>
      <span className="uv-line-text">
        {pattern ? highlight(text.rows[row], pattern, active) : text.rows[row]}
        {!goesOn(text, row) && '\n'}
      </span>
    </>
  );
}
