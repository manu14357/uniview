import type { UsageNode } from './api';

export interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

/**
 * Shares a box out by sizes, in pieces that are as near to squares as they can be.
 * The largest begins at the top left. The answer is in the order of `sizes`; nothing gets a box without room.
 */
export function squarify(sizes: readonly number[], box: Box): Box[] {
  const boxes = sizes.map((): Box => ({ left: box.left, top: box.top, width: 0, height: 0 }));
  const order = [...sizes.keys()].filter((i) => sizes[i] > 0).sort((a, b) => sizes[b] - sizes[a] || a - b);
  const total = order.reduce((sum, i) => sum + sizes[i], 0);
  const scale = (Math.max(box.width, 0) * Math.max(box.height, 0)) / total;
  if (!(scale > 0)) return boxes;
  let { left, top, width, height } = box;
  let from = 0;
  while (from < order.length) {
    const side = Math.min(width, height);
    // What is left over by rounding has no room any more.
    if (!(side > 0)) break;
    const largest = sizes[order[from]] * scale;
    let to = from;
    let sum = 0;
    let worst = Infinity;
    // A line along the shorter side takes one more as long as its pieces get no longer by that.
    while (to < order.length) {
      const area = sizes[order[to]] * scale;
      const all = sum + area;
      const longest = Math.max((side * side * largest) / (all * all), (all * all) / (side * side * area));
      if (longest > worst) break;
      worst = longest;
      sum = all;
      to++;
    }
    const isUpright = width >= height;
    const thick = Math.min(sum / side, isUpright ? width : height);
    let along = isUpright ? top : left;
    for (const i of order.slice(from, to)) {
      const length = (sizes[i] * scale * side) / sum;
      boxes[i] = isUpright ? { left, top: along, width: thick, height: length } : { left: along, top, width: length, height: thick };
      along += length;
    }
    if (isUpright) {
      left += thick;
      width -= thick;
    } else {
      top += thick;
      height -= thick;
    }
    from = to;
  }
  return boxes;
}

export interface Tile {
  node: UsageNode;
  box: Box;
  /** 1 for what is in the folder itself. */
  level: number;
  /** What is inside of it is drawn in it, below its name. */
  isOpen: boolean;
}

export const MOST_TILES = 1500;
const MOST_LEVELS = 3;
/** Smaller than this it cannot be seen or pointed at. */
const LEAST = 4;
/** For the name of a folder above what is in it. */
const HEAD = 20;
const EDGE = 2;
const LEAST_OPEN = { width: 56, height: 52 };

const areaOf = ({ width, height }: Box) => width * height;

/** All boxes of a folder, those of folders before what is in them. When there are too many, the smallest stay closed. */
export function tilesOf(folder: UsageNode, width: number, height: number, most = MOST_TILES): Tile[] {
  const tiles: Tile[] = [];
  const fill = (nodes: readonly UsageNode[], box: Box, level: number): Tile[] => {
    const boxes = squarify(nodes.map(({ size }) => size), box);
    const own = nodes.map((node, i): Tile => ({ node, box: boxes[i], level, isOpen: false })).filter((tile) => tile.box.width >= LEAST && tile.box.height >= LEAST);
    own.length = Math.min(own.length, most - tiles.length);
    tiles.push(...own);
    return own;
  };
  let open = fill(folder.children, { left: 0, top: 0, width, height }, 1);
  for (let level = 2; level <= MOST_LEVELS && tiles.length < most; level++) {
    const next: Tile[] = [];
    const largest = open.filter(({ node, box }) => node.children.length > 0 && node.size > 0 && box.width >= LEAST_OPEN.width && box.height >= LEAST_OPEN.height).sort((a, b) => areaOf(b.box) - areaOf(a.box));
    for (const tile of largest) {
      if (tiles.length >= most) break;
      const { box } = tile;
      const inside = fill(tile.node.children, { left: box.left + EDGE, top: box.top + HEAD, width: box.width - 2 * EDGE, height: box.height - HEAD - EDGE }, level);
      tile.isOpen = inside.length > 0;
      next.push(...inside);
    }
    open = next;
  }
  return tiles;
}
