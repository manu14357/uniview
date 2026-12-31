import { LINK_SIZE, MATRIX_SIZE, VERTEX_STRIDE, type ModelScene } from '../protocol';
import type { Vec3 } from '../camera';
import { boxOf } from '../partScene';
import type { Edge } from './edges';
import { add, cross, distance, dot, length, placed, scale, sizeOf, sub, turned, unit } from './space';

/** The box around what is shown: its middle, and half of each of its sides. */
export interface Box {
  middle: Vec3;
  sides: [Vec3, Vec3, Vec3];
}

/** Round things of one size. */
export interface Round {
  radius: number;
  /** How many there are: the two ends of a hole are one. */
  count: number;
  circles: { center: Vec3; axis: Vec3 }[];
}

/** To look at more corners takes too long; the boxes around the parts then do. */
const MOST_CORNERS = 3e6;
/** An assembly has too many holes to name them all. */
const MOST_PLACED = 12;
const MOST_ROUNDS = 6;

/** The numbers of the placed meshes that are shown. */
function shownIn({ links, info }: ModelScene, isShown: (node: number) => boolean): number[] {
  const found: number[] = [];
  for (let i = 0; i * LINK_SIZE < links.length; i++) {
    const mesh = info.meshes[links[i * LINK_SIZE]];
    if (isShown(links[i * LINK_SIZE + 1]) && mesh[1] + mesh[3] > 0) found.push(i);
  }
  return found;
}

const matrixOf = ({ matrices }: ModelScene, i: number) => matrices.subarray(i * MATRIX_SIZE, (i + 1) * MATRIX_SIZE);

/** The box around what is shown, as tight as it can be. A single part has its own: it can stand at an angle. */
export function boxAround(scene: ModelScene, isShown: (node: number) => boolean): Box | null {
  const { info, blocks, links } = scene;
  const shown = shownIn(scene, isShown);
  if (shown.length === 0) return null;
  if (shown.length === 1) {
    const m = matrixOf(scene, shown[0]);
    const half = info.meshes[links[shown[0] * LINK_SIZE]];
    const axes: Vec3[] = [[half[4], 0, 0], [0, half[5], 0], [0, 0, half[6]]];
    return { middle: placed(m, [0, 0, 0]), sides: axes.map((axis) => turned(m, axis)) as Box['sides'] };
  }
  let box = [Infinity, Infinity, Infinity, -Infinity, -Infinity, -Infinity];
  if (shown.reduce((sum, i) => sum + info.meshes[links[i * LINK_SIZE]][1], 0) <= MOST_CORNERS) {
    for (const i of shown) {
      const m = matrixOf(scene, i);
      const [first, count, firstPoint, points, , , , block] = info.meshes[links[i * LINK_SIZE]];
      const { vertices, indices, edges } = blocks[block];
      const numbers = new DataView(vertices.buffer, vertices.byteOffset, vertices.byteLength);
      const reach = (x: number, y: number, z: number) => {
        for (let k = 0; k < 3; k++) {
          const v = m[4 * k] * x + m[4 * k + 1] * y + m[4 * k + 2] * z + m[4 * k + 3];
          if (v < box[k]) box[k] = v;
          if (v > box[k + 3]) box[k + 3] = v;
        }
      };
      for (let k = first; k < first + count; k++) {
        const at = indices[k] * VERTEX_STRIDE;
        reach(numbers.getFloat32(at, true), numbers.getFloat32(at + 4, true), numbers.getFloat32(at + 8, true));
      }
      if (count === 0) for (let k = firstPoint; k < firstPoint + points; k++) reach(edges[3 * k], edges[3 * k + 1], edges[3 * k + 2]);
    }
  } else {
    const nodes = info.nodes.map((_, node) => isShown(node));
    box = boxOf(scene, nodes) ?? box;
  }
  if (!(box[0] <= box[3])) return null;
  const half = [0, 1, 2].map((k) => (box[k + 3] - box[k]) / 2);
  return { middle: [0, 1, 2].map((k) => (box[k] + box[k + 3]) / 2) as Vec3, sides: [[half[0], 0, 0], [0, half[1], 0], [0, 0, half[2]]] };
}

/** The most telling holes and round ends of what is shown; none of an assembly with many parts. */
export function roundsOf(scene: ModelScene, isShown: (node: number) => boolean, edgesOf: (mesh: number) => readonly Edge[]): Round[] {
  const shown = shownIn(scene, isShown);
  if (shown.length > MOST_PLACED) return [];
  const all: { radius: number; center: Vec3; axis: Vec3 }[] = [];
  for (const i of shown) {
    const m = matrixOf(scene, i);
    for (const edge of edgesOf(scene.links[i * LINK_SIZE])) {
      if (edge.kind === 'circle') all.push({ radius: edge.radius * sizeOf(m), center: placed(m, edge.center), axis: unit(turned(m, edge.axis)) });
    }
  }
  all.sort((a, b) => a.radius - b.radius);
  const groups: (typeof all)[] = [];
  for (const circle of all) {
    const group = groups[groups.length - 1];
    if (group && circle.radius - group[0].radius <= Math.max(1e-3, group[0].radius * 1e-3)) group.push(circle);
    else groups.push([circle]);
  }
  return groups
    .map((circles): Round => {
      const { radius } = circles[0];
      const lines: { at: Vec3; way: Vec3 }[] = [];
      for (const { center, axis } of circles) {
        const isKnown = lines.some(({ at, way }) => length(cross(way, axis)) < 1e-2 && length(cross(sub(center, at), way)) <= Math.max(0.01, radius * 0.02));
        if (!isKnown) lines.push({ at: center, way: axis });
      }
      return { radius, count: lines.length, circles };
    })
    .sort((a, b) => b.radius * Math.sqrt(b.count) - a.radius * Math.sqrt(a.count))
    .slice(0, MOST_ROUNDS);
}

/** The edge of a box, of the four along one of its sides, that is outermost on the screen. */
export function outerEdge({ middle, sides }: Box, along: number, project: (p: Vec3) => { x: number; y: number }): [Vec3, Vec3] {
  const [u, v] = [sides[(along + 1) % 3], sides[(along + 2) % 3]];
  const center = project(middle);
  const edges = [[1, 1], [1, -1], [-1, 1], [-1, -1]].map(([a, b]): [Vec3, Vec3] => {
    const at = add(add(middle, u, a), v, b);
    return [add(at, sides[along], -1), add(at, sides[along])];
  });
  const off = edges.map(([a, b]) => {
    const [p, q] = [project(a), project(b)];
    const size = Math.hypot(q.x - p.x, q.y - p.y) || 1;
    // Below and to the left is where dimensions are looked for.
    const middleY = (p.y + q.y) / 2 - center.y;
    const middleX = (p.x + q.x) / 2 - center.x;
    return Math.abs((q.x - p.x) * (center.y - p.y) - (q.y - p.y) * (center.x - p.x)) / size + (middleY > 0 ? 0.5 : 0) + (middleX < 0 ? 0.4 : 0); // the cube is on the right
  });
  return edges[off.indexOf(Math.max(...off))];
}

/** The length of a side of a box. */
export const sideLength = ({ sides }: Box, along: number) => 2 * length(sides[along]);
/** The circle of a group that is closest to who looks at it. */
export function closest({ circles }: Round, back: Vec3): { center: Vec3; axis: Vec3 } {
  return circles.reduce((best, circle) => (dot(circle.center, back) > dot(best.center, back) + 1e-6 * distance(circle.center, best.center) ? circle : best));
}
/** The point of a circle that lies furthest into a direction. */
export function rimPoint({ center, axis }: { center: Vec3; axis: Vec3 }, radius: number, toward: Vec3): Vec3 {
  const flat = sub(toward, scale(axis, dot(toward, axis)));
  return length(flat) < 1e-9 ? center : add(center, unit(flat), radius);
}
