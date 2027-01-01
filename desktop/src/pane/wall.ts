import type { Block, Group, Layout, Wall } from './layout';

/** What is not known yet is as wide as most pictures. */
export const USUAL_SHAPE = 4 / 3;
/** Wider and higher ones are cut off at their sides: one alone must not fill the page. */
const WIDEST = 3.2;
const NARROWEST = 0.45;
/** A line that is not full is not pulled apart much more than this. */
const MOST_GROWN = 1.35;

interface WallPlan {
  /** Of the whole view. */
  width: number;
  /** A line of pictures is about so high. */
  height: number;
  /** Between pictures. */
  space: number;
  heading: number;
  /** Between two groups. */
  gap: number;
  /** Free room around all. */
  edge: number;
  /** The groups that are cards of one size, such as folders. */
  cards: { key: string; width: number; height: number };
  /** Width divided by height, by the number of the cell. */
  shapeOf: (index: number) => number;
}

/** Pictures in lines that are as wide as the view, each picture in its own proportions. */
export function layOutWall(groups: readonly Group[], { width, height, space, heading, gap, edge, cards, shapeOf }: WallPlan): Layout {
  const count = groups.reduce((sum, { entries }) => sum + entries.length, 0);
  const wall: Wall = { lines: [], lineOf: new Uint32Array(count), lefts: new Float64Array(count), widths: new Float64Array(count) };
  const inside = Math.max(width - 2 * edge, 1);
  const blocks: Block[] = [];
  let from = 0;
  let start = edge;

  /** A line of cells with their widths, at a height that all of them have. */
  const addLine = (first: number, widths: readonly number[], top: number, high: number) => {
    let left = edge;
    widths.forEach((wide, i) => {
      wall.lineOf[first + i] = wall.lines.length;
      wall.lefts[first + i] = left;
      wall.widths[first + i] = wide;
      left += wide + space;
    });
    wall.lines.push({ from: first, count: widths.length, top, height: high });
  };

  for (const { key, label, entries } of groups) {
    if (!entries.length) continue;
    const body = start + (label ? heading : 0);
    let top = body;
    const end = from + entries.length;
    if (key === cards.key) {
      const across = Math.max(Math.floor((inside + space) / (cards.width + space)), 1);
      const wide = Math.min(cards.width, inside);
      for (let first = from; first < end; first += across) {
        addLine(first, Array<number>(Math.min(across, end - first)).fill(wide), top, cards.height);
        top += cards.height + space;
      }
    } else {
      let first = from;
      let shapes: number[] = [];
      let sum = 0;
      /** So high the pictures are when they fill the line together. */
      const fullHeight = (shape: number, many: number) => (inside - space * (many - 1)) / shape;
      const close = (high: number) => {
        addLine(first, shapes.map((shape) => shape * high), top, high);
        top += high + space;
        first += shapes.length;
        shapes = [];
        sum = 0;
      };
      for (let index = from; index < end; index++) {
        const shape = Math.min(Math.max(shapeOf(index), NARROWEST), WIDEST);
        const without = shapes.length ? fullHeight(sum, shapes.length) : Infinity;
        const withIt = fullHeight(sum + shape, shapes.length + 1);
        // It goes to where the line comes nearest to the wanted height.
        if (withIt < height && without - height < height - withIt) close(without);
        shapes.push(shape);
        sum += shape;
        const own = fullHeight(sum, shapes.length);
        if (own <= height) close(own);
      }
      if (shapes.length) {
        // The last line ends where its pictures end, and is only filled when little is missing.
        const own = fullHeight(sum, shapes.length);
        close(own <= height * MOST_GROWN ? own : height);
      }
    }
    blocks.push({ key, label, from, count: entries.length, start, body, end: top - space });
    start = top - space + gap;
    from = end;
  }
  const last = blocks.at(-1);
  return { flow: { isDown: true, across: 1, width: 0, height, heading, gap, edge, side: edge }, blocks, length: last ? last.end + edge : 0, side: edge, wall };
}
