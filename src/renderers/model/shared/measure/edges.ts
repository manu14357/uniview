import type { MeshRange, ModelBlock } from '../protocol';
import type { Vec3 } from '../camera';
import { add, angle, cross, distance, dot, fitCircle, length, scale, sub, unit, type Circle } from './space';

/** An edge as somebody means it who points at it. */
export type Edge = {
  /** What is drawn of it. */
  lines: Vec3[][];
  length: number;
} & (
  | { kind: 'line'; ends: [Vec3, Vec3] }
  | ({ kind: 'circle' } & Circle)
  | ({ kind: 'arc'; ends: [Vec3, Vec3]; turn: number } & Circle)
  | { kind: 'curve'; ends: [Vec3, Vec3] }
);

/** More than this is not put in order: it would take too long for a click. */
const MOST_POINTS = 1.2e6;
/** From one piece of a circle to the next. A hexagon turns by 60 degrees; the smallest holes of a large model are nearly as coarse. */
const MOST_TURN = (59 * Math.PI) / 180;
const FEWEST_PIECES = 4;
/** A corner of an outline: 25 degrees. */
const SHARP = (25 * Math.PI) / 180;

/** One number for each distinct point; `count` of them from `first` on. */
export function weld(points: Float32Array, first: number, count: number): { ids: Uint32Array; distinct: number } {
  const bits = new Uint32Array(points.buffer, points.byteOffset, points.length);
  const ids = new Uint32Array(count);
  let size = 16;
  while (size < count * 2) size *= 2;
  const slots = new Uint32Array(size); // 1 + the place of a point
  let distinct = 0;
  for (let i = 0; i < count; i++) {
    const at = 3 * (first + i);
    // A zero can have a sign.
    const [x, y, z] = [bits[at] === 0x80000000 ? 0 : bits[at], bits[at + 1] === 0x80000000 ? 0 : bits[at + 1], bits[at + 2] === 0x80000000 ? 0 : bits[at + 2]];
    let hash = Math.imul(x ^ (x >>> 15), 0x9e3779b1) ^ Math.imul(y ^ (y >>> 13), 0x85ebca77) ^ Math.imul(z ^ (z >>> 16), 0xc2b2ae3d);
    hash ^= hash >>> 15;
    for (let slot = hash & (size - 1); ; slot = (slot + 1) & (size - 1)) {
      if (slots[slot] === 0) {
        slots[slot] = i + 1;
        ids[i] = distinct++;
        break;
      }
      const other = 3 * (first + slots[slot] - 1);
      if (points[other] === points[at] && points[other + 1] === points[at + 1] && points[other + 2] === points[at + 2]) {
        ids[i] = ids[slots[slot] - 1];
        break;
      }
    }
  }
  return { ids, distinct };
}

interface Chain {
  points: Vec3[];
  isClosed: boolean;
}

/** Puts the pieces of edges together, up to where three or more of them meet. */
export function chainsOf(points: Float32Array, first: number, count: number): Chain[] {
  const { ids, distinct } = weld(points, first, count);
  const pieces: [number, number][] = [];
  const known = new Set<number>();
  const uses = new Uint32Array(distinct);
  /** Of a point in the middle of an edge, its two pieces. */
  const at = new Int32Array(distinct * 2).fill(-1);
  const place = new Uint32Array(distinct);
  for (let i = 0; i + 1 < count; i += 2) {
    const [a, b] = [ids[i], ids[i + 1]];
    const key = Math.min(a, b) * distinct + Math.max(a, b);
    if (a === b || known.has(key)) continue; // two faces can bring the same edge
    known.add(key);
    [place[a], place[b]] = [first + i, first + i + 1];
    for (const end of [a, b]) if (uses[end]++ < 2) at[2 * end + uses[end] - 1] = pieces.length;
    pieces.push([a, b]);
  }
  const point = (id: number): Vec3 => [points[3 * place[id]], points[3 * place[id] + 1], points[3 * place[id] + 2]];
  const isUsed = new Uint8Array(pieces.length);
  const chains: Chain[] = [];
  const follow = (start: number, piece: number) => {
    const row = [start];
    for (let end = start, next = piece; ; ) {
      isUsed[next] = 1;
      end = pieces[next][0] === end ? pieces[next][1] : pieces[next][0];
      row.push(end);
      if (end === start || uses[end] !== 2) break;
      next = at[2 * end] === next ? at[2 * end + 1] : at[2 * end];
      if (isUsed[next]) break;
    }
    chains.push({ points: row.map(point), isClosed: row[0] === row[row.length - 1] });
  };
  pieces.forEach(([a, b], i) => {
    if (isUsed[i]) return;
    if (uses[a] !== 2) follow(a, i);
    else if (uses[b] !== 2) follow(b, i);
  });
  // What is left goes round.
  pieces.forEach(([a], i) => isUsed[i] || follow(a, i));
  return chains;
}

const lengthOf = (points: readonly Vec3[]) => points.slice(1).reduce((sum, p, i) => sum + distance(points[i], p), 0);

function isStraight(points: readonly Vec3[], near: number): boolean {
  const [from, to] = [points[0], points[points.length - 1]];
  const way = sub(to, from);
  const size = length(way);
  if (size <= near) return false;
  return points.every((p) => length(cross(sub(p, from), way)) / size <= near);
}

/** The circle that points run along, if they do. */
function circleOf(points: readonly Vec3[], near: number): (Circle & { turn: number }) | null {
  const n = points.length - 1;
  if (n < FEWEST_PIECES) return null;
  // Square to all chords, more exact than from three points.
  let axis: Vec3 = [0, 0, 0];
  const middle = scale(points.slice(0, n).reduce((sum, p) => add(sum, p)), 1 / n);
  for (let i = 0; i < n; i++) axis = add(axis, cross(sub(points[i], middle), sub(points[i + 1], middle)));
  if (length(axis) <= near * near) return null;
  axis = unit(axis);
  const circle = fitCircle(points, axis);
  if (!circle || !(circle.radius > 0)) return null;
  const { center, radius } = circle;
  const most = Math.max(near, radius * 1e-3);
  if (circle.off > most || points.some((p) => Math.abs(dot(sub(p, center), axis)) > most)) return null;
  let turn = 0;
  for (let i = 0; i < n; i++) {
    const [a, b] = [sub(points[i], center), sub(points[i + 1], center)];
    const step = Math.atan2(dot(cross(a, b), axis), dot(a, b));
    if (step <= 0 || step > MOST_TURN) return null;
    turn += step;
  }
  return { center, axis, radius, turn };
}

/** Where a chain changes from one kind of edge to another: at its corners, and where an arc goes on as a line. */
function partsOf(points: readonly Vec3[], near: number): Vec3[][] {
  const parts: Vec3[][] = [];
  const n = points.length - 1;
  const ways = points.slice(1).map((p, i) => sub(p, points[i]));
  const sizes = ways.map(length);
  let from = 0;
  while (from < n) {
    let to = from + 1;
    // A round part has pieces of about the same length and turns evenly.
    const isAlike = (i: number) => {
      const turn = angle(ways[i - 1], ways[i]);
      if (turn > MOST_TURN || sizes[i] > 1.8 * sizes[i - 1] || sizes[i - 1] > 1.8 * sizes[i]) return false;
      if (i < from + 2) return true;
      const before = angle(ways[i - 2], ways[i - 1]);
      return Math.abs(turn - before) <= 0.5 * Math.max(turn, before) + 1e-3;
    };
    while (to < n && isAlike(to)) to++;
    if (to - from < FEWEST_PIECES) {
      to = from + 1;
      while (to < n && isStraight(points.slice(from, to + 2), near)) to++;
    }
    parts.push(points.slice(from, to + 1));
    from = to;
  }
  return parts;
}

function edgeOf(points: Vec3[], near: number): Edge | null {
  const ends: [Vec3, Vec3] = [points[0], points[points.length - 1]];
  if (points.length === 2 || isStraight(points, near)) return { kind: 'line', ends, lines: [ends], length: distance(...ends) };
  const circle = circleOf(points, near);
  if (!circle) return null;
  const { turn, ...round } = circle;
  if (turn > 2 * Math.PI - 1e-3) return { kind: 'circle', ...round, lines: [points], length: 2 * Math.PI * round.radius };
  return { kind: 'arc', ...round, ends, turn, lines: [points], length: turn * round.radius };
}

/** Halves and quarters of the same circle become a circle. */
function joinArcs(edges: Edge[], near: number): Edge[] {
  type Arc = Extract<Edge, { kind: 'arc' }>;
  const groups: Arc[][] = [];
  const cells = new Map<string, Arc[][]>();
  const others: Edge[] = [];
  for (const edge of edges) {
    if (edge.kind !== 'arc') {
      others.push(edge);
      continue;
    }
    const most = Math.max(near * 4, edge.radius * 2e-3);
    const key = edge.radius.toPrecision(2);
    const cell = cells.get(key) ?? cells.set(key, []).get(key)!;
    const group = cell.find(
      ([a]) => distance(a.center, edge.center) <= most && Math.abs(a.radius - edge.radius) <= most && length(cross(a.axis, edge.axis)) < 1e-2,
    );
    if (group) group.push(edge);
    else {
      const own = [edge];
      cell.push(own);
      groups.push(own);
    }
  }
  return others.concat(
    groups.flatMap((group): Edge[] => {
      if (group.reduce((sum, { turn }) => sum + turn, 0) < 2 * Math.PI - 1e-2) return group;
      const { center, axis, radius } = group[0];
      return [{ kind: 'circle', center, axis, radius, lines: group.flatMap(({ lines }) => lines), length: 2 * Math.PI * radius }];
    }),
  );
}

/** The edges of a mesh, around its own middle. */
export function edgesOf(block: ModelBlock, [, , first, count, hx, hy, hz]: MeshRange): Edge[] {
  if (count === 0 || count > MOST_POINTS) return [];
  // The points have seven digits.
  const near = Math.max(hx, hy, hz) * 4e-6;
  const edges = chainsOf(block.edges, first, count).flatMap(({ points, isClosed }): Edge[] => {
    const whole = edgeOf(points, near);
    if (whole) return [whole];
    let row = points;
    if (isClosed) {
      // It starts at a corner, or where a line goes on as an arc: there the pieces have another length.
      const n = points.length - 1;
      const ways = points.slice(1).map((p, i) => sub(p, points[i]));
      let start = 0;
      let most = 0;
      for (let i = 0; i < n; i++) {
        const [before, after] = [ways[(i + n - 1) % n], ways[i]];
        const change = Math.abs(Math.log(length(after) / length(before))) + (angle(before, after) > SHARP ? 100 : 0);
        if (change > most) [start, most] = [i, change];
      }
      row = [...points.slice(start, n), ...points.slice(0, start + 1)];
    }
    const parts = partsOf(row, near).map((part) => ({ part, edge: edgeOf(part, near) }));
    // Mostly short lines: a free curve, which is one edge.
    const known = parts.filter(({ part, edge }) => edge && (edge.kind !== 'line' || edge.length > 0.1 * lengthOf(row) || part.length > 2));
    const isFree = known.reduce((sum, { edge }) => sum + edge!.length, 0) < 0.6 * lengthOf(row);
    if (isFree) return [{ kind: 'curve', ends: [row[0], row[row.length - 1]], lines: [row], length: lengthOf(row) }];
    return parts.map(({ part, edge }) => edge ?? { kind: 'curve', ends: [part[0], part[part.length - 1]], lines: [part], length: lengthOf(part) });
  });
  return joinArcs(edges, near);
}
