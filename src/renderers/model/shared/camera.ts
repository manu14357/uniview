/** An orthographic camera that turns around an upright axis, as CAD viewers do. */

export type Vec3 = [number, number, number];

export interface Camera {
  /** Angle around the up axis, in radians. */
  yaw: number;
  /** Angle above the ground, in radians. Past 90 degrees the model is upside down. */
  pitch: number;
  /** The point in the middle of the screen. */
  target: Vec3;
  /** CSS pixels per millimetre. */
  scale: number;
}

export interface Basis {
  right: Vec3;
  up: Vec3;
  /** From the model to the viewer. */
  back: Vec3;
}

const DEGREE = Math.PI / 180;

/** Standard views as [yaw, pitch], for a model whose front looks along -Y (or +Z when Y is up). */
export const STANDARD_VIEWS = {
  Isometric: [-45 * DEGREE, 35.264 * DEGREE],
  Front: [-90 * DEGREE, 0],
  Back: [90 * DEGREE, 0],
  Right: [0, 0],
  Left: [180 * DEGREE, 0],
  Top: [-90 * DEGREE, 90 * DEGREE],
  Bottom: [-90 * DEGREE, -90 * DEGREE],
} as const;

export type StandardView = keyof typeof STANDARD_VIEWS;

export const dot = (a: Vec3, b: Vec3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];

/** Axes of the screen in model space. */
export function cameraBasis(yaw: number, pitch: number, yUp: boolean): Basis {
  const [cy, sy, cp, sp] = [Math.cos(yaw), Math.sin(yaw), Math.cos(pitch), Math.sin(pitch)];
  // Worked out with Z up; a Y-up model is the same one tipped over.
  const turn = ([x, y, z]: Vec3): Vec3 => (yUp ? [x, z, -y] : [x, y, z]);
  return {
    right: turn([-sy, cy, 0]),
    up: turn([-sp * cy, -sp * sy, cp]),
    back: turn([cp * cy, cp * sy, sp]),
  };
}

/** The angle nearest to `from` that is `to` or full turns away from it. */
export function nearestAngle(from: number, to: number): number {
  return to + Math.round((from - to) / (2 * Math.PI)) * 2 * Math.PI;
}

/** The yaw and pitch from which one looks at the model from `direction`, given with Z up. */
export function viewFrom([x, y, z]: Vec3): [yaw: number, pitch: number] {
  const across = Math.hypot(x, y);
  // From right above or below, the front stays at the bottom.
  return [across < 1e-6 ? -90 * DEGREE : Math.atan2(y, x), Math.atan2(z, across)];
}

/** The target with which `pivot` stays at its place on the screen when the axes change. */
export function targetAround(pivot: Vec3, target: Vec3, before: Basis, after: Basis): Vec3 {
  const offset = pivot.map((v, k) => v - target[k]) as Vec3;
  const [x, y, z] = [dot(offset, before.right), dot(offset, before.up), dot(offset, before.back)];
  return pivot.map((v, k) => v - after.right[k] * x - after.up[k] * y - after.back[k] * z) as Vec3;
}

/** Pixels per millimetre at which a box of this half size fits the screen. */
export function fitModelScale(half: Vec3, basis: Basis, width: number, height: number, margin = 0.08): number {
  const reach = (axis: Vec3) => half.reduce((sum, h, k) => sum + h * Math.abs(axis[k]), 0);
  const usable = 1 - 2 * margin;
  return Math.min(
    (width * usable) / Math.max(2 * reach(basis.right), 1e-6),
    (height * usable) / Math.max(2 * reach(basis.up), 1e-6),
  );
}
