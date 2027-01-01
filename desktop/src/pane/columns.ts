import { DEFAULTS, type Column, type Settings } from '../state/settings';
import type { SortKey } from '../types';

export const LABELS: Record<SortKey, string> = { name: 'Name', modified: 'Changed', created: 'Created', kind: 'Kind', size: 'Size' };
export const COLUMNS: readonly Column[] = ['modified', 'created', 'kind', 'size'];

export const LEAST_WIDTH = 48;
export const MOST_WIDTH = 1200;
/** The name keeps at least this while it takes what the others leave. */
const LEAST_NAME = 180;
/** Between two columns, and at both ends of a row. As in pane.css. */
const GAP = 12;
const ENDS = 36;

type Widths = Settings['columnWidths'];

/** Until the user chooses a width for the name, it takes the room that the other columns leave. */
export const isFilling = (widths: Widths) => widths.name === DEFAULTS.columnWidths.name;

/** A width that is chosen, and never the one that stands for none. */
export function chosenWidth(column: SortKey, width: number): number {
  const whole = Math.round(Math.min(Math.max(width, LEAST_WIDTH), MOST_WIDTH));
  return column === 'name' && whole === DEFAULTS.columnWidths.name ? whole + 1 : whole;
}

/** The columns for the style of all rows at once, and how wide a row is at least. */
export function templateOf(columns: readonly Column[], widths: Widths): { template: string; least: number } {
  const name = isFilling(widths) ? `minmax(${LEAST_NAME}px, 1fr)` : `${widths.name}px`;
  const least = (isFilling(widths) ? LEAST_NAME : widths.name) + columns.reduce((sum, column) => sum + widths[column] + GAP, 0) + ENDS;
  return { template: [name, ...columns.map((column) => `${widths[column]}px`)].join(' '), least };
}

/** A column at another place among the others. */
export function movedColumn(columns: readonly Column[], column: Column, to: number): Column[] {
  const rest = columns.filter((other) => other !== column);
  return [...rest.slice(0, to), column, ...rest.slice(to)];
}

/** Takes a column out, or puts it back where it usually is. */
export function switchedColumn(columns: readonly Column[], column: Column): Column[] {
  if (columns.includes(column)) return columns.filter((other) => other !== column);
  const at = columns.findIndex((other) => COLUMNS.indexOf(other) > COLUMNS.indexOf(column));
  return movedColumn(columns, column, at < 0 ? columns.length : at);
}

/** The newest and the largest come first, and names from A on. */
export const isDescending = (sort: SortKey, isReversed: boolean) => (sort !== 'name' && sort !== 'kind') !== isReversed;

const HEIGHTS: Record<Settings['density'], number> = { compact: 26, normal: 34, roomy: 42 };

/** How much larger than usual the letters are. Smaller ones keep the usual room. */
export const textScale = ({ textSize }: Pick<Settings, 'textSize'>) => Math.max(1, textSize / 100);

export const rowHeight = (settings: Pick<Settings, 'density' | 'textSize'>) => Math.round(HEIGHTS[settings.density] * textScale(settings));
