/** How the cells of a view follow each other. */
export interface Flow {
  /** Lines one below another, scrolled down. Otherwise lines are columns beside each other, scrolled sideways. */
  isDown: boolean;
  /** Cells in a line. */
  across: number;
  /** Of a cell. A width of 0 is that of the whole view. */
  width: number;
  height: number;
  /** The height of a heading above a group. */
  heading: number;
  /** Between two groups. */
  gap: number;
  /** Free room before the first line and after the last one, and beside the lines. */
  edge: number;
  side: number;
}

/** Cells below one heading. Places are along the way that is scrolled. */
export interface Block {
  key: string;
  label: string;
  /** The number of its first cell. */
  from: number;
  count: number;
  start: number;
  /** Where the first line begins, below the heading. */
  body: number;
  end: number;
}

/** Lines of cells that are not of the same width, as src/pane/wall.ts makes them. The lines are in the order of their cells. */
export interface Wall {
  lines: { from: number; count: number; top: number; height: number }[];
  /** Of each cell: the number of its line, and its place in it. */
  lineOf: Uint32Array;
  lefts: Float64Array;
  widths: Float64Array;
}

export interface Layout {
  flow: Flow;
  blocks: Block[];
  /** From the first cell to the last, along the way that is scrolled. */
  length: number;
  /** Before the first cell of each line. */
  side: number;
  /** With this, the places of the cells are in here and do not follow from `flow`. */
  wall?: Wall;
}

export interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

export interface Group {
  key: string;
  label: string;
  entries: { readonly length: number };
}

const lineOf = ({ isDown, width, height }: Flow) => (isDown ? height : width);

/** Where everything is. It takes one step for each group, whatever is in it. */
export function layOut(groups: readonly Group[], flow: Flow): Layout {
  const blocks: Block[] = [];
  let from = 0;
  let start = flow.edge;
  for (const { key, label, entries } of groups) {
    if (!entries.length) continue;
    const body = start + (flow.isDown && label ? flow.heading : 0);
    const end = body + Math.ceil(entries.length / flow.across) * lineOf(flow);
    blocks.push({ key, label, from, count: entries.length, start, body, end });
    from += entries.length;
    start = end + flow.gap;
  }
  const last = blocks.at(-1);
  // Sideways the headings are above the columns, and make all of them begin lower.
  const side = flow.side + (!flow.isDown && blocks.some(({ label }) => label) ? flow.heading : 0);
  return { flow, blocks, length: last ? last.end + flow.edge : 0, side };
}

const blockOf = ({ blocks }: Layout, index: number) => blocks.findLastIndex(({ from }) => from <= index);

/** The place of a cell, or `null` when there is none of this number. */
export function cellAt(layout: Layout, index: number): Box | null {
  const { flow, side } = layout;
  const block = layout.blocks[blockOf(layout, index)];
  if (!block || index < 0 || index >= block.from + block.count) return null;
  if (layout.wall) {
    const { lines, lineOf: line, lefts, widths } = layout.wall;
    const { top, height } = lines[line[index]];
    return { left: lefts[index], top, width: widths[index], height };
  }
  const along = block.body + Math.floor((index - block.from) / flow.across) * lineOf(flow);
  const beside = side + ((index - block.from) % flow.across) * (flow.isDown ? flow.width : flow.height);
  return { left: flow.isDown ? beside : along, top: flow.isDown ? along : beside, width: flow.width, height: flow.height };
}

/** The first line of a wall that ends below a place. */
function lineAt({ lines }: Wall, place: number): number {
  let [low, high] = [0, lines.length];
  while (low < high) {
    const middle = (low + high) >> 1;
    if (lines[middle].top + lines[middle].height > place) high = middle;
    else low = middle + 1;
  }
  return low;
}

function cellsOfWall({ blocks, wall }: { blocks: Block[]; wall: Wall }, start: number, end: number): { block: Block; from: number; to: number }[] {
  const { lines } = wall;
  const first = lineAt(wall, start);
  let last = first;
  while (last < lines.length && lines[last].top < end) last++;
  const [from, to] = first < last ? [lines[first].from, lines[last - 1].from + lines[last - 1].count] : [0, 0];
  return blocks
    .filter((block) => block.end > start && block.start < end)
    .map((block) => {
      const within = (index: number) => Math.min(Math.max(index, block.from), block.from + block.count);
      return { block, from: within(from), to: within(to) };
    });
}

/** The groups that show between two places, each with the cells of its lines there. */
export function cellsBetween({ flow, blocks, wall }: Layout, start: number, end: number): { block: Block; from: number; to: number }[] {
  if (wall) return cellsOfWall({ blocks, wall }, start, end);
  const line = lineOf(flow);
  return blocks
    .filter((block) => block.end > start && block.start < end)
    .map((block) => {
      const first = Math.max(0, Math.floor((start - block.body) / line));
      const last = Math.max(0, Math.ceil((end - block.body) / line));
      return { block, from: Math.min(block.from + first * flow.across, block.from + block.count), to: Math.min(block.from + last * flow.across, block.from + block.count) };
    });
}

/** The cells that a box drawn with the pointer touches, in their order. */
export function cellsInBox(layout: Layout, box: Box): number[] {
  const { flow, side, wall } = layout;
  if (wall) {
    return cellsOfWall({ blocks: layout.blocks, wall }, box.top, box.top + box.height).flatMap(({ from, to }) =>
      Array.from({ length: to - from }, (_, i) => from + i).filter((index) => wall.lefts[index] < box.left + box.width && wall.lefts[index] + wall.widths[index] > box.left),
    );
  }
  const [start, end] = flow.isDown ? [box.top, box.top + box.height] : [box.left, box.left + box.width];
  const [near, far] = flow.isDown ? [box.left, box.left + box.width] : [box.top, box.top + box.height];
  const across = flow.isDown ? flow.width : flow.height;
  const first = across ? Math.max(0, Math.floor((near - side) / across)) : 0;
  const last = across ? Math.min(flow.across - 1, Math.floor((far - side) / across)) : 0;
  const cells: number[] = [];
  for (const { block, from, to } of cellsBetween(layout, start, end)) {
    for (let line = from; line < to; line += flow.across) {
      for (let beside = first; beside <= last && line + beside < block.from + block.count; beside++) cells.push(line + beside);
    }
  }
  return cells;
}

/** One line on or back, at the same place in it. */
function nextLine(layout: Layout, index: number, by: 1 | -1): number {
  const { blocks, flow } = layout;
  const at = blockOf(layout, index);
  const { from, count } = blocks[at];
  const own = index - from;
  const beside = own % flow.across;
  const lines = Math.ceil(count / flow.across);
  const line = Math.floor(own / flow.across) + by;
  if (line >= 0 && line < lines) return from + Math.min(line * flow.across + beside, count - 1);
  const other = blocks[at + by];
  if (!other) return index;
  const start = by > 0 ? 0 : Math.floor((other.count - 1) / flow.across) * flow.across;
  return other.from + Math.min(start + beside, other.count - 1);
}

/** The cell one line on or back that is most below or above this one. */
function nextInWall({ lines, lineOf: line, lefts, widths }: Wall, index: number, by: 1 | -1): number {
  const next = lines[line[index] + by] as Wall['lines'][number] | undefined;
  if (!next) return index;
  const middle = lefts[index] + widths[index] / 2;
  let nearest = next.from;
  let least = Infinity;
  for (let i = next.from; i < next.from + next.count; i++) {
    // Nothing between when it is right over it.
    const away = Math.max(lefts[i] - middle, middle - lefts[i] - widths[i], 0);
    if (away < least) [nearest, least] = [i, away];
  }
  return nearest;
}

function stepInWall(wall: Wall, at: number, key: string, page: number): number | null {
  const last = wall.lineOf.length - 1;
  if (key === 'Home') return 0;
  if (key === 'End') return last;
  if (key === 'ArrowDown') return nextInWall(wall, at, 1);
  if (key === 'ArrowUp') return nextInWall(wall, at, -1);
  if (key === 'ArrowRight') return Math.min(at + 1, last);
  if (key === 'ArrowLeft') return Math.max(at - 1, 0);
  if (key !== 'PageDown' && key !== 'PageUp') return null;
  const by = key === 'PageDown' ? 1 : -1;
  const { top } = wall.lines[wall.lineOf[at]];
  let place = at;
  for (let next = nextInWall(wall, place, by); next !== place; next = nextInWall(wall, place, by)) {
    const line = wall.lines[wall.lineOf[next]];
    // At least one line, and no more than are seen at once.
    if (place !== at && Math.abs(line.top - top) + line.height > page) break;
    place = next;
  }
  return place;
}

/** Where a key leads to from a cell, or `null` when it means nothing in this view. `page`: how much is seen at once. */
export function stepFrom(layout: Layout, index: number, key: string, page: number): number | null {
  const { flow, blocks } = layout;
  const last = blocks.at(-1);
  if (!last) return null;
  const end = last.from + last.count - 1;
  const at = Math.min(Math.max(index, 0), end);
  if (layout.wall) return stepInWall(layout.wall, at, key, page);
  const [on, back, next, before] = flow.isDown ? ['ArrowDown', 'ArrowUp', 'ArrowRight', 'ArrowLeft'] : ['ArrowRight', 'ArrowLeft', 'ArrowDown', 'ArrowUp'];
  if (key === 'Home') return 0;
  if (key === 'End') return end;
  if (key === on) return nextLine(layout, at, 1);
  if (key === back) return nextLine(layout, at, -1);
  if (key === next || key === before) return flow.across === 1 ? null : Math.min(Math.max(at + (key === next ? 1 : -1), 0), end);
  if (key !== 'PageDown' && key !== 'PageUp') return null;
  let place = at;
  for (let line = Math.max(1, Math.floor(page / lineOf(flow)) - 1); line > 0; line--) place = nextLine(layout, place, key === 'PageDown' ? 1 : -1);
  return place;
}
