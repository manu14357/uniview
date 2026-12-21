import { VERTEX_STRIDE, type MeshRange } from './protocol';

/**
 * Simple versions of a mesh, for when it is small on the screen: how many cells
 * its diagonal has. All corners in a cell become one, so that nothing moves by
 * more than about a cell.
 */
export const CELLS = [64, 24, 8] as const;
/** Below so many pixels, edges are not drawn at all; see `ModelView`. */
const CELLS_WITH_EDGES = 12;
/** A version with more than this share of the one before is not worth its memory. */
const WORTH = 0.7;
/** Stands for the count of a version that is not there: the one before is drawn. */
export const AS_BEFORE = -1;

/** First index, index count, first edge point, edge point count. */
export type SimpleRange = [number, number, number, number];

/** Simple versions of the meshes of one block. */
export interface SimpleBlock {
  /** Numbers of vertices of the block itself. */
  indices: Uint32Array<ArrayBuffer>;
  edges: Float32Array<ArrayBuffer>;
  /** For each mesh one per entry of {@link CELLS}. */
  ranges: SimpleRange[][];
}

/** A list of numbers that grows. */
class List<T extends Uint32Array<ArrayBuffer> | Float32Array<ArrayBuffer>> {
  length = 0;
  constructor(private data: T) {}

  /** Makes room for `count` more and gives the memory. */
  reserve(count: number): T {
    if (this.length + count > this.data.length) {
      const larger = new (this.data.constructor as new (length: number) => T)(
        Math.max(this.length + count, this.data.length * 2),
      );
      larger.set(this.data.subarray(0, this.length));
      this.data = larger;
    }
    return this.data;
  }

  /** A copy: the memory can move. */
  slice(from: number): T {
    return this.data.slice(from, this.length) as T;
  }

}

/** A hash table from three numbers to one. */
class Table {
  private keys = new Int32Array(0);
  private values = new Uint32Array(0);
  private mask = 0;

  /** Empties it, with room for `count` entries. */
  clear(count: number): void {
    const size = 2 ** Math.ceil(Math.log2(count * 2 + 2));
    if (this.values.length < size) {
      this.keys = new Int32Array(size * 3);
      this.values = new Uint32Array(size);
    } else this.values.fill(0, 0, size);
    this.mask = size - 1;
  }

  /** The value for a key, which is `value` if there was none. That must not be 0. */
  add(a: number, b: number, c: number, value: number): number {
    const { keys, values, mask } = this;
    let hash = Math.imul(a, 0x9e3779b1) ^ Math.imul(b, 0x85ebca6b) ^ Math.imul(c, 0xc2b2ae35);
    hash ^= hash >>> 15;
    for (let slot = hash & mask; ; slot = (slot + 1) & mask) {
      const known = values[slot];
      if (known === 0) {
        keys[slot * 3] = a;
        keys[slot * 3 + 1] = b;
        keys[slot * 3 + 2] = c;
        values[slot] = value;
        return value;
      }
      if (keys[slot * 3] === a && keys[slot * 3 + 1] === b && keys[slot * 3 + 2] === c) return known;
    }
  }
}

/** Makes the simple versions of some meshes of a block. */
export function simplifyBlock(
  { vertices, indices, edges }: { vertices: Uint8Array; indices: Uint32Array; edges: Float32Array },
  meshes: readonly MeshRange[],
): SimpleBlock {
  const positions = new Float32Array(vertices.buffer, vertices.byteOffset, vertices.byteLength / 4);
  const signs = new Int8Array(vertices.buffer, vertices.byteOffset, vertices.byteLength);
  const colors = new Int32Array(vertices.buffer, vertices.byteOffset, vertices.byteLength / 4);
  const stride = VERTEX_STRIDE / 4;
  const outIndices = new List(new Uint32Array(1 << 16));
  const outEdges = new List(new Float32Array(1 << 16));
  const corners = new Table();
  const known = new Table();

  /** The side a normal shows to: faces that meet at an edge keep their own shade. */
  const sideOf = (vertex: number) => {
    const at = vertex * VERTEX_STRIDE + 12;
    const [x, y, z] = [signs[at], signs[at + 1], signs[at + 2]];
    const [ax, ay, az] = [Math.abs(x), Math.abs(y), Math.abs(z)];
    if (ax >= ay && ax >= az) return x < 0 ? 1 : 0;
    if (ay >= az) return y < 0 ? 3 : 2;
    return z < 0 ? 5 : 4;
  };

  const faces = (from: Uint32Array, cell: number): number => {
    const start = outIndices.length;
    const out = outIndices.reserve(from.length);
    corners.clear(from.length);
    known.clear(from.length / 3);
    const cornerOf = (vertex: number) => {
      const at = vertex * stride;
      const x = Math.floor(positions[at] / cell) + 512;
      const y = Math.floor(positions[at + 1] / cell) + 512;
      const z = Math.floor(positions[at + 2] / cell) + 512;
      return corners.add(x | (y << 10) | (z << 20), sideOf(vertex), colors[at + 4], vertex + 1) - 1;
    };
    let end = start;
    for (let i = 0; i < from.length; i += 3) {
      const a = cornerOf(from[i]);
      const b = cornerOf(from[i + 1]);
      const c = cornerOf(from[i + 2]);
      if (a === b || b === c || a === c) continue;
      const low = Math.min(a, b, c);
      const high = Math.max(a, b, c);
      if (known.add(low, a + b + c - low - high, high, i + 1) !== i + 1) continue;
      out[end++] = a;
      out[end++] = b;
      out[end++] = c;
    }
    outIndices.length = end;
    return end - start;
  };

  const lines = (from: Float32Array, cell: number): number => {
    const start = outEdges.length;
    const out = outEdges.reserve(from.length);
    corners.clear(from.length / 3);
    known.clear(from.length / 6);
    const cornerOf = (point: number) => {
      const x = Math.floor(from[point * 3] / cell);
      const y = Math.floor(from[point * 3 + 1] / cell);
      const z = Math.floor(from[point * 3 + 2] / cell);
      return corners.add(x, y, z, point + 1) - 1;
    };
    let end = start;
    for (let point = 0; point * 3 < from.length; point += 2) {
      const a = cornerOf(point);
      const b = cornerOf(point + 1);
      if (a === b || known.add(Math.min(a, b), Math.max(a, b), 0, point + 1) !== point + 1) continue;
      for (const corner of [a, b]) {
        for (let k = 0; k < 3; k++) out[end++] = from[corner * 3 + k];
      }
    }
    outEdges.length = end;
    return (end - start) / 3;
  };

  const ranges = meshes.map(([first, count, firstEdge, edgeCount, x, y, z]): SimpleRange[] => {
    const size = 2 * Math.hypot(x, y, z);
    let source = indices.subarray(first, first + count);
    let lineSource = edges.subarray(firstEdge * 3, (firstEdge + edgeCount) * 3);
    let [drawn, drawnPoints] = [count, edgeCount];
    return CELLS.map((cells) => {
      const cell = size / cells;
      const range: SimpleRange = [outIndices.length, AS_BEFORE, outEdges.length / 3, AS_BEFORE];
      // The next version is made from this one, which is faster.
      const count = faces(source, cell);
      source = outIndices.slice(range[0]);
      if (count <= drawn * WORTH) range[1] = drawn = count;
      else outIndices.length = range[0];
      if (cells < CELLS_WITH_EDGES) return range;
      const points = lines(lineSource, cell);
      lineSource = outEdges.slice(range[2] * 3);
      if (points <= drawnPoints * WORTH) range[3] = drawnPoints = points;
      else outEdges.length = range[2] * 3;
      return range;
    });
  });
  return { indices: outIndices.slice(0), edges: outEdges.slice(0), ranges };
}
