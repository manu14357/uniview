/** Kinds of lines by their number in the file, with how strong each one is. */
const THIN = 1;
const MEDIUM = 2;
const DASHED = 3;
const DOTTED = 4;
const THICK = 5;
const DOUBLE = 6;
const HAIR = 7;

interface Kind {
  width: number;
  dash: number[];
  /** Where two cells want different lines, the stronger one is drawn. */
  strength: number;
}

const KINDS: Kind[] = [
  { width: 0, dash: [], strength: 0 },
  { width: 1, dash: [], strength: 7 },
  { width: 2, dash: [], strength: 11 },
  { width: 1, dash: [3, 1], strength: 5 },
  { width: 1, dash: [2, 2], strength: 4 },
  { width: 3, dash: [], strength: 13 },
  { width: 3, dash: [], strength: 12 },
  { width: 1, dash: [1, 1], strength: 1 },
  { width: 2, dash: [9, 3], strength: 10 },
  { width: 1, dash: [9, 3, 3, 3], strength: 3 },
  { width: 2, dash: [9, 3, 3, 3], strength: 9 },
  { width: 1, dash: [9, 3, 3, 3, 3, 3], strength: 2 },
  { width: 2, dash: [9, 3, 3, 3, 3, 3], strength: 8 },
  { width: 2, dash: [11, 1, 5, 1], strength: 6 },
];

interface Segment {
  from: number;
  to: number;
  kind: number;
  color: string;
}

/**
 * The borders in view. They are gathered first, because neighbours share an
 * edge and because dashes must run on from cell to cell.
 */
export class Borders {
  /** Lines from left to right by their height, and lines down by their place. */
  private readonly across = new Map<number, Segment[]>();
  private readonly down = new Map<number, Segment[]>();

  clear(): void {
    this.across.clear();
    this.down.clear();
  }

  /** Add an edge on the pixel `at`, from `from` up to but not including `to`. */
  add(isAcross: boolean, at: number, from: number, to: number, kind: number, color: string): void {
    if (!KINDS[kind]?.width || to <= from) return;
    const lists = isAcross ? this.across : this.down;
    const list = lists.get(at);
    if (!list) {
      lists.set(at, [{ from, to, kind, color }]);
      return;
    }
    // Usually the neighbour's line for the same edge, or the one right before.
    for (let i = list.length - 1; i >= 0; i--) {
      const other = list[i];
      if (other.from === from && other.to === to) {
        if (KINDS[kind].strength >= KINDS[other.kind].strength) list[i] = { from, to, kind, color };
        return;
      }
    }
    list.push({ from, to, kind, color });
  }

  paint(context: CanvasRenderingContext2D, scale: number): void {
    this.paintLines(context, this.across, true, scale);
    this.paintLines(context, this.down, false, scale);
    context.setLineDash([]);
  }

  private paintLines(context: CanvasRenderingContext2D, lists: Map<number, Segment[]>, isAcross: boolean, scale: number) {
    for (const [at, list] of lists) {
      list.sort((a, b) => a.from - b.from);
      let run: Segment | null = null;
      for (const segment of list) {
        if (run && run.to >= segment.from && run.kind === segment.kind && run.color === segment.color) {
          run.to = Math.max(run.to, segment.to);
        } else {
          if (run) line(context, isAcross, at, run, scale);
          run = { ...segment };
        }
      }
      if (run) line(context, isAcross, at, run, scale);
    }
  }
}

/** Whole pixels of a line at this scale. */
export function lineWidth(kind: number, scale: number): number {
  return Math.max(1, Math.round((KINDS[kind]?.width ?? 0) * Math.min(scale, 4) * 0.9));
}

function line(context: CanvasRenderingContext2D, isAcross: boolean, at: number, { from, to, kind, color }: Segment, scale: number) {
  const width = lineWidth(kind, scale);
  const first = at - Math.floor(width / 2);
  // Corners are closed by going on for half of the width.
  const ends = kind === MEDIUM || kind === THICK || kind === DOUBLE ? Math.floor(width / 2) : 0;
  const [start, end] = [from - 1 - ends, to + ends];
  context.fillStyle = color;
  const bar = (offset: number, thickness: number) => {
    if (isAcross) context.fillRect(start, first + offset, end - start, thickness);
    else context.fillRect(first + offset, start, thickness, end - start);
  };
  if (kind === DOUBLE) {
    const thickness = Math.max(1, Math.round(width / 3));
    bar(0, thickness);
    bar(Math.max(width, thickness + 2) - thickness, thickness);
  } else if (kind === THIN || kind === MEDIUM || kind === THICK) {
    bar(0, width);
  } else {
    const unit = kind === HAIR || kind === DOTTED || kind === DASHED ? Math.max(1, Math.round(scale)) : Math.max(1, scale);
    context.strokeStyle = color;
    context.lineWidth = width;
    context.setLineDash(KINDS[kind].dash.map((n) => n * unit));
    context.beginPath();
    const middle = first + width / 2;
    if (isAcross) {
      context.moveTo(start, middle);
      context.lineTo(end, middle);
    } else {
      context.moveTo(middle, start);
      context.lineTo(middle, end);
    }
    context.stroke();
  }
}

/** A diagonal line through a cell. */
export function diagonal(
  context: CanvasRenderingContext2D,
  [x, y, width, height]: [number, number, number, number],
  isUp: boolean,
  kind: number,
  color: string,
  scale: number,
): void {
  context.save();
  context.beginPath();
  context.rect(x, y, width, height);
  context.clip();
  context.strokeStyle = color;
  context.lineWidth = lineWidth(kind === DOUBLE ? THIN : kind, scale);
  context.setLineDash((KINDS[kind]?.dash ?? []).map((n) => n * scale));
  const offsets = kind === DOUBLE ? [-1.5 * scale, 1.5 * scale] : [0];
  for (const offset of offsets) {
    context.beginPath();
    context.moveTo(x, (isUp ? y + height : y) + offset);
    context.lineTo(x + width, (isUp ? y : y + height) + offset);
    context.stroke();
  }
  context.restore();
}
