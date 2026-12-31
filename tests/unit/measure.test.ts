import { describe, expect, it } from 'vitest';
import type { Vec3 } from '../../src/renderers/model/shared/camera';
import { boxAround, roundsOf } from '../../src/renderers/model/shared/measure/automatic';
import { edgesOf, type Edge } from '../../src/renderers/model/shared/measure/edges';
import { Faces } from '../../src/renderers/model/shared/measure/faces';
import { between, edgeItem, faceItem, valuesOf, type Item } from '../../src/renderers/model/shared/measure/items';
import type { MeshRange, ModelBlock, ModelScene } from '../../src/renderers/model/shared/protocol';

const PLACE = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0];

/** Edges as the engines write them: each line as its pieces. */
function edgeBlock(lines: Vec3[][]): [ModelBlock, MeshRange] {
  const numbers = lines.flatMap((line) => line.slice(1).flatMap((p, i) => [...line[i], ...p]));
  return [{ vertices: new Uint8Array(0), indices: new Uint32Array(0), edges: new Float32Array(numbers) }, [0, 0, 0, numbers.length / 3, 20, 20, 20, 0]];
}
const found = (lines: Vec3[][]) => edgesOf(...edgeBlock(lines));
const arc = (radius: number, from: number, to: number, pieces: number, [x, y, z]: Vec3 = [0, 0, 0]): Vec3[] =>
  Array.from({ length: pieces + 1 }, (_, i) => {
    const at = from + ((to - from) * i) / pieces;
    return [x + radius * Math.cos(at), y + radius * Math.sin(at), z];
  });
const TURN = 2 * Math.PI;

/** Triangles with corners of their own per face. */
function faceMesh(faces: Vec3[][][]): [ModelBlock, MeshRange] {
  const points: Vec3[] = [];
  const indices: number[] = [];
  for (const face of faces) {
    const known = new Map<string, number>();
    for (const corner of face.flat()) {
      const key = corner.map((v) => v.toFixed(6)).join();
      if (!known.has(key)) {
        known.set(key, points.length);
        points.push(corner);
      }
      indices.push(known.get(key)!);
    }
  }
  const vertices = new DataView(new ArrayBuffer(points.length * 20));
  points.forEach((p, i) => p.forEach((v, k) => vertices.setFloat32(20 * i + 4 * k, v, true)));
  return [{ vertices: new Uint8Array(vertices.buffer), indices: new Uint32Array(indices), edges: new Float32Array(0) }, [0, indices.length, 0, 0, 20, 20, 20, 0]];
}
const quad = (a: Vec3, b: Vec3, c: Vec3, d: Vec3): Vec3[][] => [[a, b, c], [a, c, d]];
const tube = (radius: number, height: number, pieces: number): Vec3[][] =>
  Array.from({ length: pieces }, (_, i) => {
    const [[a], [b]] = [arc(radius, (TURN * i) / pieces, 9, 1), arc(radius, (TURN * ((i + 1) % pieces)) / pieces, 9, 1)];
    const up = ([x, y]: Vec3): Vec3 => [x, y, height];
    return quad(a, b, up(b), up(a));
  }).flat();

const kinds = (edges: readonly Edge[]) => edges.map(({ kind }) => kind).sort();
const only = <K extends Edge['kind']>(edges: readonly Edge[], kind: K) => edges.filter((edge): edge is Extract<Edge, { kind: K }> => edge.kind === kind);

describe('the edges of a part', () => {
  it('are lines between the corners of a box', () => {
    const c = (i: number): Vec3 => [i & 1 ? 10 : 0, i & 2 ? 20 : 0, i & 4 ? 5 : 0];
    const pairs = [[0, 1], [1, 3], [3, 2], [2, 0], [4, 5], [5, 7], [7, 6], [6, 4], [0, 4], [1, 5], [2, 6], [3, 7]];
    const edges = found(pairs.map(([a, b]) => [c(a), c(b)]));
    expect(kinds(edges)).toEqual(Array(12).fill('line'));
    expect(edges.map((edge) => edge.length).sort((a, b) => a - b)).toEqual([5, 5, 5, 5, 10, 10, 10, 10, 20, 20, 20, 20]);
  });

  it('are circles, also of two halves and as coarse as small holes are', () => {
    for (const lines of [[arc(4, 0, TURN, 32)], [arc(4, 0, Math.PI, 16), arc(4, Math.PI, TURN, 16)], [arc(4, 0, TURN, 7)]]) {
      const [circle, ...others] = found(lines);
      expect(others).toEqual([]);
      expect(circle.kind).toBe('circle');
      expect(only([circle], 'circle')[0].radius).toBeCloseTo(4, 4);
      expect(circle.length).toBeCloseTo(8 * Math.PI, 3);
    }
  });

  it('are lines for a hexagon and a square, though their corners are on a circle', () => {
    expect(kinds(found([arc(4, 0, TURN, 6)]))).toEqual(Array(6).fill('line'));
    expect(kinds(found([arc(4, 0, TURN, 4)]))).toEqual(Array(4).fill('line'));
  });

  it('are the lines and the arcs of a slot that is one line in the file', () => {
    const slot: Vec3[] = [...arc(3, -Math.PI / 2, Math.PI / 2, 12, [10, 0, 0]), ...arc(3, Math.PI / 2, (3 * Math.PI) / 2, 12, [-10, 0, 0])];
    const edges = found([[...slot, slot[0]]]);
    expect(kinds(edges)).toEqual(['arc', 'arc', 'line', 'line']);
    expect(only(edges, 'line').map((edge) => edge.length.toFixed(3))).toEqual(['20.000', '20.000']);
    for (const edge of only(edges, 'arc')) expect(edge.radius).toBeCloseTo(3, 4);
  });

  it('are curves where they are nothing simpler, and each only once', () => {
    const wave = Array.from({ length: 40 }, (_, i): Vec3 => [i / 4, Math.sin(i / 4), 0]);
    const edges = found([wave, wave]);
    expect(kinds(edges)).toEqual(['curve']);
    expect(edges[0].length).toBeCloseTo(wave.slice(1).reduce((sum, [x, y], i) => sum + Math.hypot(x - wave[i][0], y - wave[i][1]), 0), 3);
  });
});

describe('the face at a point', () => {
  it('is flat, with its area', () => {
    const faces = new Faces(...faceMesh([quad([0, 0, 0], [10, 0, 0], [10, 4, 0], [0, 4, 0]), quad([0, 0, 3], [10, 0, 3], [10, 4, 3], [0, 4, 3])]));
    const face = faces.at([2, 1, 3], [0, 0, 1])!;
    expect(face).toMatchObject({ kind: 'plane', normal: [0, 0, 1] });
    expect(face.area).toBeCloseTo(40, 4);
    expect(face.lines).toHaveLength(4);
  });

  it('is the wall of a hole, with its diameter', () => {
    const faces = new Faces(...faceMesh([tube(2.5, 8, 24)]));
    const face = faces.at([2.5 * Math.cos(0.13), 2.5 * Math.sin(0.13), 4], [-1, 0, 0])!;
    expect(face.kind).toBe('cylinder');
    expect(face.kind === 'cylinder' && [face.radius, Math.abs(face.axis[2])].map((v) => v.toFixed(3))).toEqual(['2.500', '1.000']);
  });

  it('goes on over triangles that share no corners, as in STL and some glTF files', () => {
    const faces = new Faces(...faceMesh([...tube(5, 8, 48).map((triangle) => [triangle]), [[[-9, -9, 9], [9, -9, 9], [0, 9, 9]]]]));
    const face = faces.at([5, 0, 4], [-1, 0.01, 0])!;
    expect(face.kind === 'cylinder' && face.radius.toFixed(3)).toBe('5.000');
    // Drawn is only its outline: the two rims.
    expect(face.lines).toHaveLength(2 * 48);
  });
});

describe('what is between two things', () => {
  const plane = (z: number, normal: Vec3 = [0, 0, 1]): Item => ({ kind: 'plane', at: [1, 2, z], lines: [], normal, area: 1 });
  const line = (a: Vec3, b: Vec3): Item => ({ kind: 'line', at: a, lines: [[a, b]], ends: [a, b], length: 1 });
  const circle = (center: Vec3, radius = 2): Item => ({ kind: 'circle', at: center, lines: [], center, axis: [0, 0, 1], radius });
  const texts = (a: Item, b: Item) => between(a, b).values.map(({ name, text }) => `${name} ${text}`);

  it('is the distance of parallel faces and edges, and the angle of others', () => {
    expect(texts(plane(3), plane(28, [0, 0, -1]))).toEqual(['Distance 25 mm']);
    expect(texts(plane(3), plane(9, [0, Math.SQRT1_2, Math.SQRT1_2]))).toEqual(['Angle 45°']);
    expect(texts(line([0, 0, 0], [5, 0, 0]), line([9, 7, 0], [2, 7, 0]))).toEqual(['Distance 7 mm']);
    expect(texts(line([0, 0, 0], [5, 0, 0]), line([0, 0, 0], [0, 7, 0]))).toEqual(['Angle 90°']);
    expect(texts(plane(3), line([0, 0, 8], [5, 0, 8]))).toEqual(['Distance 5 mm']);
    expect(texts(plane(3), line([0, 0, 8], [0, 0, 20]))).toEqual(['Angle 90°']);
  });

  it('is measured from the centres of holes', () => {
    expect(texts(circle([0, 0, 0]), circle([30, 40, 0]))).toEqual(['Between centres 50 mm', 'X · Y · Z 30 · 40 · 0']);
    expect(texts(circle([0, 0, 0]), line([-9, 12, 0], [9, 12, 0]))).toEqual(['Distance 12 mm']);
    const hole = (x: number): Item => ({ kind: 'cylinder', at: [x + 2, 0, 5], lines: [], center: [x, 0, 0], axis: [0, 0, 1], radius: 2 });
    expect(texts(hole(0), hole(-16))).toEqual(['Between axes 16 mm']);
  });

  it('counts in the size of the place, as parts can be scaled', () => {
    const twice = PLACE.map((v) => v * 2);
    const [edge] = found([arc(4, 0, TURN, 32)]);
    expect(valuesOf(edgeItem(edge, twice, [0, 0, 0]))[0].text).toBe('⌀ 16 mm');
    expect(valuesOf(faceItem({ kind: 'plane', at: [0, 0, 0], normal: [0, 0, 1], area: 10, lines: [] }, twice, [0, 0, 0]))[0].text).toBe('40 mm²');
  });
});

describe('the dimensions of a model from the start', () => {
  /** A plate of 40 x 20 x 5 with four holes and a bore, turned by 45 degrees. */
  const lines = [0, 5].flatMap((z) => [...[[-15, -7], [15, -7], [15, 7], [-15, 7]].map(([x, y]) => arc(1.5, 0, TURN, 24, [x, y, z - 2.5])), arc(6, 0, TURN, 36, [0, 0, z - 2.5])]);
  const [{ edges }] = edgeBlock(lines);
  const [{ vertices, indices }] = faceMesh([quad([-20, -10, -2.5], [20, -10, -2.5], [20, 10, -2.5], [-20, 10, -2.5]), quad([-20, -10, 2.5], [20, -10, 2.5], [20, 10, 2.5], [-20, 10, 2.5])]);
  const s = Math.SQRT1_2;
  const scene = (count: number): ModelScene => ({
    info: { version: '', yUp: false, transparent: false, bounds: [-30, -30, -3, 30, 30, 3], notes: [], meshes: [[0, indices.length, 0, edges.length / 3, 20, 10, 2.5, 0]], nodes: Array.from({ length: count }, () => ({ name: '' })) },
    blocks: [{ vertices, indices, edges }],
    matrices: new Float32Array(Array.from({ length: count }, (_, i) => [s, -s, 0, 100 * i, s, s, 0, 0, 0, 0, 1, 0]).flat()),
    links: new Uint32Array(Array.from({ length: count }, (_, i) => [0, i, 0]).flat()),
  });
  const read = (mesh: number, of: ModelScene) => edgesOf(of.blocks[0], of.info.meshes[mesh]);
  const sizes = (of: ModelScene, isShown = (_: number) => true) => boxAround(of, isShown)!.sides.map((side) => (2 * Math.hypot(...side)).toFixed(2));

  it('are those of a single part itself, though it stands at an angle', () => {
    expect(sizes(scene(1))).toEqual(['40.00', '20.00', '5.00']);
    expect(sizes(scene(3), (node) => node === 2)).toEqual(['40.00', '20.00', '5.00']);
  });

  it('are the tight box around several parts', () => {
    expect(sizes(scene(2))).toEqual([(100 + 60 * s).toFixed(2), (60 * s).toFixed(2), '5.00']);
    expect(boxAround(scene(2), () => false)).toBeNull();
  });

  it('are the sizes of the holes, each counted once', () => {
    const one = scene(1);
    expect(roundsOf(one, () => true, (mesh) => read(mesh, one)).map(({ radius, count }) => [radius.toFixed(2), count])).toEqual([['6.00', 1], ['1.50', 4]]);
    const many = scene(13);
    expect(roundsOf(many, () => true, (mesh) => read(mesh, many))).toEqual([]);
  });
});
