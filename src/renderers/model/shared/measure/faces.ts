import { VERTEX_STRIDE, type MeshRange, type ModelBlock } from '../protocol';
import type { Vec3 } from '../camera';
import { weld } from './edges';
import { add, cross, distance, dot, fitCircle, length, scale, squareTo, sub, unit, type Circle } from './space';

/** The surface that somebody points at. */
export type Face = { area: number; lines: Vec3[][] } & (
  | { kind: 'plane'; at: Vec3; normal: Vec3 }
  | ({ kind: 'cylinder' } & Circle)
  | { kind: 'sphere'; center: Vec3; radius: number }
  | { kind: 'surface' }
);

/** The outline of a larger face is not drawn. */
const MOST_OUTLINE = 6000;
const MOST_FITTED = 20_000;
/** Faces of files that only store triangles go on over sides that bend less than this: 12 degrees. */
const SMOOTH = Math.cos((12 * Math.PI) / 180);

/** Finds the face of a mesh at a point of it. */
export class Faces {
  private readonly positions: Float32Array;
  /** For each triangle the lowest one of its face. */
  private group: Uint32Array | null = null;

  constructor(
    private readonly block: ModelBlock,
    private readonly mesh: MeshRange,
  ) {
    const { vertices } = block;
    // Three numbers of four bytes, and eight bytes of other things.
    this.positions =
      vertices.byteOffset % 4 === 0
        ? new Float32Array(vertices.buffer, vertices.byteOffset, vertices.byteLength / 4)
        : new Float32Array(vertices.slice().buffer);
  }

  private get triangles() {
    return this.mesh[1] / 3;
  }

  private corner(triangle: number, corner: number): number {
    return this.block.indices[this.mesh[0] + 3 * triangle + corner];
  }

  private point(vertex: number): Vec3 {
    const at = (vertex * VERTEX_STRIDE) / 4;
    return [this.positions[at], this.positions[at + 1], this.positions[at + 2]];
  }

  private corners(triangle: number): [Vec3, Vec3, Vec3] {
    return [0, 1, 2].map((k) => this.point(this.corner(triangle, k))) as [Vec3, Vec3, Vec3];
  }

  /** The triangle that a line through `at` meets closest to it. */
  private hit(at: Vec3, way: Vec3): number {
    const { positions, triangles } = this;
    const step = VERTEX_STRIDE / 4;
    let found = -1;
    let closest = Infinity;
    for (let t = 0; t < triangles; t++) {
      const [a, b, c] = [this.corner(t, 0) * step, this.corner(t, 1) * step, this.corner(t, 2) * step];
      const [ax, ay, az] = [positions[a] - at[0], positions[a + 1] - at[1], positions[a + 2] - at[2]];
      const [ux, uy, uz] = [positions[b] - positions[a], positions[b + 1] - positions[a + 1], positions[b + 2] - positions[a + 2]];
      const [vx, vy, vz] = [positions[c] - positions[a], positions[c + 1] - positions[a + 1], positions[c + 2] - positions[a + 2]];
      const [px, py, pz] = [way[1] * vz - way[2] * vy, way[2] * vx - way[0] * vz, way[0] * vy - way[1] * vx];
      const det = ux * px + uy * py + uz * pz;
      if (det === 0) continue;
      const u = -(ax * px + ay * py + az * pz) / det;
      if (u < -1e-4 || u > 1.0001) continue;
      const [qx, qy, qz] = [az * uy - ay * uz, ax * uz - az * ux, ay * ux - ax * uy];
      const v = (way[0] * qx + way[1] * qy + way[2] * qz) / det;
      if (v < -1e-4 || u + v > 1.0001) continue;
      const far = Math.abs((vx * qx + vy * qy + vz * qz) / det);
      if (far < closest) {
        closest = far;
        found = t;
      }
    }
    return found;
  }

  /** Triangles that share corners are of one face: the engines give each face its own. */
  private groups(): Uint32Array {
    if (this.group) return this.group;
    const { triangles } = this;
    let low = Infinity;
    let high = 0;
    for (let i = 0; i < this.mesh[1]; i++) {
      const v = this.block.indices[this.mesh[0] + i];
      if (v < low) low = v;
      if (v > high) high = v;
    }
    const parent = new Uint32Array(high - low + 1).map((_, i) => i);
    const root = (i: number) => {
      while (parent[i] !== i) i = parent[i] = parent[parent[i]];
      return i;
    };
    for (let t = 0; t < triangles; t++) {
      const [a, b, c] = [0, 1, 2].map((k) => root(this.corner(t, k) - low));
      const least = Math.min(a, b, c);
      parent[a] = parent[b] = parent[c] = least;
    }
    this.group = new Uint32Array(triangles).map((_, t) => root(this.corner(t, 0) - low));
    return this.group;
  }

  /** Where every triangle stands for itself, those around one that go on smoothly. */
  private around(start: number): number[] {
    const { triangles } = this;
    const points = new Float32Array(triangles * 9);
    for (let t = 0; t < triangles; t++) this.corners(t).forEach((p, k) => points.set(p, 9 * t + 3 * k));
    const { ids, distinct } = weld(points, 0, triangles * 3);
    const beside = new Map<number, number[]>();
    const key = (t: number, k: number) => {
      const [a, b] = [ids[3 * t + k], ids[3 * t + ((k + 1) % 3)]];
      return Math.min(a, b) * distinct + Math.max(a, b);
    };
    for (let t = 0; t < triangles; t++) for (let k = 0; k < 3; k++) beside.set(key(t, k), [...(beside.get(key(t, k)) ?? []), t]);
    const normal = (t: number) => {
      const [a, b, c] = this.corners(t);
      return unit(cross(sub(b, a), sub(c, a)));
    };
    const found = new Set([start]);
    for (const t of found) {
      const own = normal(t);
      for (let k = 0; k < 3; k++) for (const other of beside.get(key(t, k))!) if (!found.has(other) && dot(own, normal(other)) > SMOOTH) found.add(other);
    }
    return [...found];
  }

  /** The face at a point, seen along `way`; both in the space of the mesh. */
  at(at: Vec3, way: Vec3): Face | null {
    const start = this.hit(at, way);
    if (start < 0) return null;
    const groups = this.groups();
    let own: number[] = [];
    for (let t = 0; t < groups.length; t++) if (groups[t] === groups[start]) own.push(t);
    if (own.length < 3 && this.triangles > own.length && this.triangles < 300_000) own = this.around(start);
    return this.face(own);
  }

  private face(own: readonly number[]): Face {
    const near = Math.max(this.mesh[4], this.mesh[5], this.mesh[6]) * 4e-6;
    const lines = this.outline(own);
    let area = 0;
    let middle: Vec3 = [0, 0, 0];
    let sum: Vec3 = [0, 0, 0];
    const normals: Vec3[] = [];
    const weights: number[] = [];
    const every = Math.ceil(own.length / MOST_FITTED);
    const points: Vec3[] = [];
    own.forEach((t, i) => {
      const [a, b, c] = this.corners(t);
      const n = cross(sub(b, a), sub(c, a));
      const twice = length(n);
      area += twice / 2;
      sum = add(sum, n);
      middle = add(middle, add(add(a, b), c), twice / 6);
      if (twice === 0 || i % every) return;
      normals.push(scale(n, 1 / twice));
      weights.push(twice);
      points.push(a, b, c);
    });
    if (area === 0) return { kind: 'surface', area, lines };
    middle = scale(middle, 1 / area);
    const normal = unit(sum);
    if (length(sum) / 2 > 0.9999 * area && points.every((p) => Math.abs(dot(sub(p, middle), normal)) <= Math.max(near * 4, Math.sqrt(area) * 1e-4)))
      return { kind: 'plane', at: middle, normal, area, lines };
    // The normals of a cylinder are all square to its axis.
    const { axis, off } = squareTo(normals, weights);
    if (off < 1e-5) {
      const circle = fitCircle(points, axis);
      if (circle && circle.off <= Math.max(near * 4, circle.radius * 2e-3) && circle.radius < 1e4 * Math.sqrt(area)) {
        const { center, radius } = circle;
        return { kind: 'cylinder', center, axis, radius, area, lines };
      }
    }
    const ball = sphereOf(points, near);
    return ball ? { kind: 'sphere', ...ball, area, lines } : { kind: 'surface', area, lines };
  }

  /** The sides that only one of the triangles has. Corners at the same place are one, whatever their numbers. */
  private outline(own: readonly number[]): Vec3[][] {
    if (own.length > 40 * MOST_OUTLINE) return [];
    const points = new Float32Array(own.length * 9);
    own.forEach((t, i) => this.corners(t).forEach((p, k) => points.set(p, 9 * i + 3 * k)));
    const { ids, distinct } = weld(points, 0, own.length * 3);
    const sides = new Map<number, [number, number] | null>();
    own.forEach((t, i) => {
      for (let k = 0; k < 3; k++) {
        const next = (k + 1) % 3;
        const [a, b] = [ids[3 * i + k], ids[3 * i + next]];
        const key = Math.min(a, b) * distinct + Math.max(a, b);
        sides.set(key, sides.has(key) ? null : [this.corner(t, k), this.corner(t, next)]);
      }
    });
    const open = [...sides.values()].filter((side) => side !== null);
    return open.length > MOST_OUTLINE ? [] : open.map(([a, b]) => [this.point(a), this.point(b)]);
  }
}

/** The ball that points are on, if they are. */
function sphereOf(points: readonly Vec3[], near: number): { center: Vec3; radius: number } | null {
  if (points.length < 12) return null;
  // Planes halfway between points that are far from each other go through the middle.
  const [a, b, c, d] = [0, 1, 2, 3].map((k) => points[Math.floor((k * (points.length - 1)) / 3)]);
  const rows = [b, c, d].map((p) => sub(p, a)) as [Vec3, Vec3, Vec3];
  const right = rows.map((row) => dot(row, row) / 2) as Vec3;
  const x = cross(rows[1], rows[2]);
  const det = dot(rows[0], x);
  if (Math.abs(det) < 1e-9 * length(rows[0]) * length(rows[1]) * length(rows[2])) return null;
  const [y, z] = [cross(rows[2], rows[0]), cross(rows[0], rows[1])];
  const center = add(a, [0, 1, 2].map((k) => (x[k] * right[0] + y[k] * right[1] + z[k] * right[2]) / det) as Vec3);
  const radius = distance(center, a);
  return points.every((p) => Math.abs(distance(p, center) - radius) <= Math.max(near * 8, radius * 2e-3)) ? { center, radius } : null;
}
