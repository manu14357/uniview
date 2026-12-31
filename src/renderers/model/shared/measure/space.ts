import type { Vec3 } from '../camera';

export const add = (a: Vec3, b: Vec3, by = 1): Vec3 => [a[0] + b[0] * by, a[1] + b[1] * by, a[2] + b[2] * by];
export const sub = (a: Vec3, b: Vec3): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
export const scale = (a: Vec3, by: number): Vec3 => [a[0] * by, a[1] * by, a[2] * by];
export const dot = (a: Vec3, b: Vec3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
export const cross = (a: Vec3, b: Vec3): Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
export const length = (a: Vec3) => Math.hypot(a[0], a[1], a[2]);
export const distance = (a: Vec3, b: Vec3) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
export const unit = (a: Vec3): Vec3 => scale(a, 1 / (length(a) || 1));
/** Between two directions, in radians. */
export const angle = (a: Vec3, b: Vec3) => Math.atan2(length(cross(a, b)), dot(a, b));

/** Two directions across `z`, which is a unit vector. */
export function across(z: Vec3): [Vec3, Vec3] {
  const x = unit(cross(Math.abs(z[0]) < 0.6 ? [1, 0, 0] : [0, 1, 0], z));
  return [x, cross(z, x)];
}

/** A place as three rows of four numbers. */
export type Matrix = ArrayLike<number>;
export const placed = (m: Matrix, [x, y, z]: Vec3): Vec3 => [
  m[0] * x + m[1] * y + m[2] * z + m[3],
  m[4] * x + m[5] * y + m[6] * z + m[7],
  m[8] * x + m[9] * y + m[10] * z + m[11],
];
export const turned = (m: Matrix, [x, y, z]: Vec3): Vec3 => [
  m[0] * x + m[1] * y + m[2] * z,
  m[4] * x + m[5] * y + m[6] * z,
  m[8] * x + m[9] * y + m[10] * z,
];
/** How much larger things are in a place. */
export function sizeOf(m: Matrix): number {
  const det = dot([m[0], m[1], m[2]], cross([m[4], m[5], m[6]], [m[8], m[9], m[10]]));
  return Math.cbrt(Math.abs(det));
}
/** The way back from a place. */
export function inverse(m: Matrix): number[] {
  const [a, b, c]: Vec3[] = [[m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]];
  const [x, y, z] = [cross(b, c), cross(c, a), cross(a, b)];
  const det = dot(a, x) || 1;
  const rows = [0, 1, 2].map((k): Vec3 => [x[k] / det, y[k] / det, z[k] / det]);
  const at: Vec3 = [m[3], m[7], m[11]];
  return rows.flatMap((row) => [...row, -dot(row, at)]);
}

/** Solves three equations, or gives `null` if they do not determine all. */
function solve(rows: [Vec3, Vec3, Vec3], right: Vec3): Vec3 | null {
  const x = cross(rows[1], rows[2]);
  const det = dot(rows[0], x);
  const size = length(rows[0]) * length(rows[1]) * length(rows[2]);
  if (Math.abs(det) <= 1e-12 * size || !size) return null;
  const [y, z] = [cross(rows[2], rows[0]), cross(rows[0], rows[1])];
  return [0, 1, 2].map((k) => (x[k] * right[0] + y[k] * right[1] + z[k] * right[2]) / det) as Vec3;
}

export interface Circle {
  center: Vec3;
  /** A unit vector. */
  axis: Vec3;
  radius: number;
}

/** The circle around an axis that fits points best. `off` is how far the farthest point is from it, seen along the axis. */
export function fitCircle(points: readonly Vec3[], axis: Vec3): (Circle & { off: number }) | null {
  const [u, v] = across(axis);
  const origin = scale(points.reduce((sum, p) => add(sum, p)), 1 / points.length);
  const flat = points.map((p) => [dot(sub(p, origin), u), dot(sub(p, origin), v)]);
  const [m0, m1, m2]: Vec3[] = [[0, 0, 0], [0, 0, 0], [0, 0, 0]];
  const right: Vec3 = [0, 0, 0];
  for (const [x, y] of flat) {
    const q = x * x + y * y;
    m0[0] += x * x;
    m0[1] += x * y;
    m0[2] += x;
    m1[1] += y * y;
    m1[2] += y;
    right[0] += x * q;
    right[1] += y * q;
    right[2] += q;
  }
  [m1[0], m2[0], m2[1], m2[2]] = [m0[1], m0[2], m1[2], flat.length];
  const found = solve([m0, m1, m2], right);
  if (!found) return null;
  const [x, y] = [found[0] / 2, found[1] / 2];
  const radius = Math.sqrt(Math.max(found[2] + x * x + y * y, 0));
  const off = flat.reduce((most, [a, b]) => Math.max(most, Math.abs(Math.hypot(a - x, b - y) - radius)), 0);
  return { center: add(add(origin, u, x), v, y), axis, radius, off };
}

/** The direction that differs least from being square to all of these, and how much it does: 0 for not at all, 1/3 for any. */
export function squareTo(directions: readonly Vec3[], weights: readonly number[]): { axis: Vec3; off: number } {
  const m = [0, 1, 2].map(() => [0, 0, 0]);
  let all = 0;
  directions.forEach((d, i) => {
    all += weights[i];
    for (let r = 0; r < 3; r++) for (let c = 0; c < 3; c++) m[r][c] += weights[i] * d[r] * d[c];
  });
  const turn = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
  // Jacobi's method: turns the matrix until only its middle is left.
  for (let round = 0; round < 24; round++) {
    const [p, q] = ([[0, 1], [0, 2], [1, 2]] as const).reduce((most, at) => (Math.abs(m[at[0]][at[1]]) > Math.abs(m[most[0]][most[1]]) ? at : most));
    if (Math.abs(m[p][q]) <= 1e-15 * all) break;
    const by = 0.5 * Math.atan2(2 * m[p][q], m[q][q] - m[p][p]);
    const [c, s] = [Math.cos(by), Math.sin(by)];
    for (const rows of [m, turn]) {
      for (const row of rows) [row[p], row[q]] = [c * row[p] - s * row[q], s * row[p] + c * row[q]];
    }
    for (let k = 0; k < 3; k++) [m[p][k], m[q][k]] = [c * m[p][k] - s * m[q][k], s * m[p][k] + c * m[q][k]];
  }
  const least = [0, 1, 2].reduce((a, b) => (m[b][b] < m[a][a] ? b : a));
  return { axis: unit([turn[0][least], turn[1][least], turn[2][least]]), off: Math.abs(m[least][least]) / (all || 1) };
}
