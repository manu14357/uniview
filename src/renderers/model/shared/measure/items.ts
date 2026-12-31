import type { Vec3 } from '../camera';
import { formatMeasured } from '../lengths';
import type { Edge } from './edges';
import type { Face } from './faces';
import { add, angle, cross, distance, dot, length, placed, sizeOf, sub, turned, unit, type Matrix } from './space';

/** Something of the model that was pointed at, where it is in the scene. */
export type Item = {
  /** Where it was pointed at. */
  at: Vec3;
  lines: Vec3[][];
} & (
  | { kind: 'point' }
  | { kind: 'line'; ends: [Vec3, Vec3]; length: number }
  | { kind: 'circle' | 'arc' | 'cylinder'; center: Vec3; axis: Vec3; radius: number }
  | { kind: 'sphere'; center: Vec3; radius: number }
  | { kind: 'plane'; normal: Vec3; area: number }
  | { kind: 'curve'; length: number }
  | { kind: 'surface'; area: number }
);

const moved = (m: Matrix, lines: readonly Vec3[][]) => lines.map((line) => line.map((p) => placed(m, p)));

export function edgeItem(edge: Edge, m: Matrix, at: Vec3): Item {
  const lines = moved(m, edge.lines);
  const size = sizeOf(m);
  switch (edge.kind) {
    case 'line':
      return { kind: 'line', at, lines, ends: [placed(m, edge.ends[0]), placed(m, edge.ends[1])], length: edge.length * size };
    case 'curve':
      return { kind: 'curve', at, lines, length: edge.length * size };
    default:
      return { kind: edge.kind, at, lines, center: placed(m, edge.center), axis: unit(turned(m, edge.axis)), radius: edge.radius * size };
  }
}

export function faceItem(face: Face, m: Matrix, at: Vec3): Item {
  const lines = moved(m, face.lines);
  const size = sizeOf(m);
  switch (face.kind) {
    case 'plane':
      return { kind: 'plane', at, lines, normal: unit(turned(m, face.normal)), area: face.area * size * size };
    case 'cylinder':
      return { kind: 'cylinder', at, lines, center: placed(m, face.center), axis: unit(turned(m, face.axis)), radius: face.radius * size };
    case 'sphere':
      return { kind: 'sphere', at, lines, center: placed(m, face.center), radius: face.radius * size };
    default:
      return { kind: 'surface', at, lines, area: face.area * size * size };
  }
}

export interface Value {
  name: string;
  /** With its unit. */
  text: string;
}

const mm = (value: number) => `${formatMeasured(value)} mm`;
const degrees = (value: number) => `${((value * 180) / Math.PI).toLocaleString(undefined, { maximumFractionDigits: 2 })}°`;

/** What is to be said of one thing alone. */
export function valuesOf(item: Item): Value[] {
  switch (item.kind) {
    case 'line':
    case 'curve':
      return [{ name: 'Length', text: mm(item.length) }];
    case 'circle':
    case 'cylinder':
    case 'sphere':
      return [
        { name: 'Diameter', text: `⌀ ${mm(2 * item.radius)}` },
        { name: 'Radius', text: mm(item.radius) },
      ];
    case 'arc':
      return [
        { name: 'Radius', text: `R ${mm(item.radius)}` },
        { name: 'Diameter', text: mm(2 * item.radius) },
      ];
    case 'plane':
    case 'surface':
      return [{ name: 'Area', text: `${formatMeasured(item.area)} mm²` }];
    default:
      return [];
  }
}

/** What is between two things. */
export type Between = { from: Vec3; to: Vec3; values: Value[]; label: string };

/** Closer to parallel than this counts as that: about a twentieth of a degree. */
const PARALLEL = 1e-3;

interface Shape {
  /** A point, a line without an end, or a plane. */
  kind: 'point' | 'line' | 'plane';
  at: Vec3;
  /** Along the line, or square to the plane. */
  way: Vec3;
  /** What it is called. */
  name: string;
}

function shapeOf(item: Item): Shape {
  switch (item.kind) {
    case 'line':
      return { kind: 'line', at: item.at, way: unit(sub(item.ends[1], item.ends[0])), name: 'edge' };
    case 'cylinder':
      // The middle of the hole beside the place that was pointed at.
      return { kind: 'line', at: add(item.center, item.axis, dot(sub(item.at, item.center), item.axis)), way: item.axis, name: 'axis' };
    case 'circle':
    case 'arc':
    case 'sphere':
      return { kind: 'point', at: item.center, way: [0, 0, 0], name: 'centre' };
    case 'plane':
      return { kind: 'plane', at: item.at, way: item.normal, name: 'face' };
    default:
      return { kind: 'point', at: item.at, way: [0, 0, 0], name: 'point' };
  }
}

const onPlane = (p: Vec3, { at, way }: Shape): Vec3 => add(p, way, dot(sub(at, p), way));
const onLine = (p: Vec3, { at, way }: Shape): Vec3 => add(at, way, dot(sub(p, at), way));

/** The distance or the angle between two things, and where it is to be drawn. */
export function between(first: Item, second: Item): Between {
  const [a, b] = [shapeOf(first), shapeOf(second)];
  const far = (from: Vec3, to: Vec3, name = 'Distance'): Between => {
    const text = mm(distance(from, to));
    const values: Value[] = [{ name, text }];
    const way = sub(to, from);
    // Along the axes of the model, unless it runs along one of them.
    if (way.filter((v) => Math.abs(v) > 0.005).length > 1) values.push({ name: 'X · Y · Z', text: way.map((v) => formatMeasured(Math.abs(v))).join(' · ') });
    return { from, to, values, label: text };
  };
  const tilted = (value: number): Between => {
    const text = degrees(value);
    return { from: first.at, to: second.at, values: [{ name: 'Angle', text }], label: text };
  };
  if (a.kind === 'point' && b.kind === 'point') return far(a.at, b.at, a.name === 'centre' && b.name === 'centre' ? 'Between centres' : 'Distance');
  if (a.kind === 'point') return b.kind === 'plane' ? far(a.at, onPlane(a.at, b)) : far(a.at, onLine(a.at, b));
  if (b.kind === 'point') return a.kind === 'plane' ? far(onPlane(b.at, a), b.at) : far(onLine(b.at, a), b.at);
  const turn = angle(a.way, b.way);
  const least = Math.min(turn, Math.PI - turn);
  if (a.kind === b.kind) {
    if (least > PARALLEL) return tilted(least);
    return a.kind === 'plane' ? far(a.at, onPlane(a.at, b)) : far(a.at, onLine(a.at, b), a.name === 'axis' && b.name === 'axis' ? 'Between axes' : 'Distance');
  }
  // A line and a plane.
  if (Math.PI / 2 - least > PARALLEL) return tilted(Math.PI / 2 - least);
  return a.kind === 'plane' ? far(onPlane(b.at, a), b.at) : far(a.at, onPlane(a.at, b));
}

/** Whether two items are the same thing. */
export function isSame(a: Item, b: Item): boolean {
  if (a.kind !== b.kind) return false;
  if (a.kind === 'point' || a.lines.length === 0) return distance(a.at, b.at) < 1e-6 * (1 + length(a.at));
  const [p, q] = [a.lines[0][0], b.lines[0][0]];
  return a.lines.length === b.lines.length && distance(p, q) < 1e-6 * (1 + length(p)) && a.lines[0].length === b.lines[0].length;
}

/** The point of a line that is closest to a line of sight, and how far along the sight it is. */
export function nearestOn(a: Vec3, b: Vec3, from: Vec3, sight: Vec3): Vec3 {
  const [way, off] = [sub(b, a), sub(a, from)];
  const n = cross(way, sight);
  const size = dot(n, n);
  const t = size > 0 ? -dot(cross(off, sight), n) / size : 0;
  return add(a, way, Math.min(Math.max(t, 0), 1));
}

