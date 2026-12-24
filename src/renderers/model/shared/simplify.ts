import { VERTEX_STRIDE, type MeshRange } from './protocol';

/**
 * Simple versions of a mesh, for when it is small on the screen: how many cells
 * its diagonal has. All corners in a cell become one, so that nothing moves by
 * more than about a cell.
 */
export const CELLS = [448, 160, 64, 24, 8] as const;
/** With more cells there are only edges: for faces it saves too little for its memory. */
const CELLS_WITH_FACES = 160;
/** Below so many pixels, edges are not drawn at all; see `ModelView`. */
const CELLS_WITH_EDGES = 12;
/** A version with more than this share of the one before is not worth its memory. */
const WORTH = 0.7;
/** Stands for the count of a version that is not there: the one before is drawn. */
export const AS_BEFORE = -1;

/** First index, index count, and the same of its edges. */
export type SimpleRange = [number, number, number, number];

/** Simple versions of the meshes of one block. */
export interface SimpleBlock {
  /** Numbers of vertices of the block itself. Those for the same entry of {@link CELLS} are next to each other. */
  indices: Uint32Array<ArrayBuffer>;
  /** Numbers of edge points of the block, two per line. */
  edges: Uint32Array<ArrayBuffer>;
  /** For each mesh one per entry of {@link CELLS}. */
  ranges: SimpleRange[][];
}

/** A list of numbers that grows. */
class List {
  length = 0;
  private data = new Uint32Array(1 << 12);

  /** Makes room for `count` more and gives the memory. */
  reserve(count: number): Uint32Array {
    if (this.length + count > this.data.length) {
      const larger = new Uint32Array(Math.max(this.length + count, this.data.length * 2));
      larger.set(this.data.subarray(0, this.length));
      this.data = larger;
    }
    return this.data;
  }

  /** A copy: the memory can move. */
  slice(from: number): Uint32Array<ArrayBuffer> {
    return this.data.slice(from, this.length);
  }

  view(): Uint32Array {
    return this.data.subarray(0, this.length);
  }
}

/** All lists in one array, and where each starts. */
function joined(lists: readonly List[]): [Uint32Array<ArrayBuffer>, number[]] {
  const all = new Uint32Array(lists.reduce((sum, { length }) => sum + length, 0));
  let at = 0;
  const starts = lists.map((list) => {
    all.set(list.view(), at);
    at += list.length;
    return at - list.length;
  });
  return [all, starts];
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
  const outIndices = CELLS.map(() => new List());
  const outEdges = CELLS.map(() => new List());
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

  const faces = (from: Uint32Array, cell: number, list: List): number => {
    const start = list.length;
    const out = list.reserve(from.length);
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
    list.length = end;
    return end - start;
  };

  const lines = (from: Uint32Array, cell: number, list: List): number => {
    const start = list.length;
    const out = list.reserve(from.length);
    corners.clear(from.length);
    known.clear(from.length / 2);
    const cornerOf = (point: number) => {
      const x = Math.floor(edges[point * 3] / cell);
      const y = Math.floor(edges[point * 3 + 1] / cell);
      const z = Math.floor(edges[point * 3 + 2] / cell);
      return corners.add(x, y, z, point + 1) - 1;
    };
    let end = start;
    for (let i = 0; i < from.length; i += 2) {
      const a = cornerOf(from[i]);
      const b = cornerOf(from[i + 1]);
      if (a === b || known.add(Math.min(a, b), Math.max(a, b), 0, i + 1) !== i + 1) continue;
      out[end++] = a;
      out[end++] = b;
    }
    list.length = end;
    return end - start;
  };

  const ranges = meshes.map(([first, count, firstEdge, edgeCount, x, y, z]): SimpleRange[] => {
    const size = 2 * Math.hypot(x, y, z);
    let source = indices.subarray(first, first + count);
    let lineSource = new Uint32Array(edgeCount);
    for (let i = 0; i < edgeCount; i++) lineSource[i] = firstEdge + i;
    let [drawn, drawnPoints] = [count, edgeCount];
    return CELLS.map((cells, level) => {
      const cell = size / cells;
      const [list, lineList] = [outIndices[level], outEdges[level]];
      const range: SimpleRange = [list.length, AS_BEFORE, lineList.length, AS_BEFORE];
      // The next version is made from this one, which is faster.
      if (cells <= CELLS_WITH_FACES) {
        const count = faces(source, cell, list);
        source = list.slice(range[0]);
        if (count <= drawn * WORTH) range[1] = drawn = count;
        else list.length = range[0];
      }
      if (cells < CELLS_WITH_EDGES) return range;
      const points = lines(lineSource, cell, lineList);
      lineSource = lineList.slice(range[2]);
      if (points <= drawnPoints * WORTH) range[3] = drawnPoints = points;
      else lineList.length = range[2];
      return range;
    });
  });
  const [allIndices, starts] = joined(outIndices);
  const [allEdges, edgeStarts] = joined(outEdges);
  for (const versions of ranges) {
    versions.forEach((range, level) => {
      range[0] += starts[level];
      range[2] += edgeStarts[level];
    });
  }
  return { indices: allIndices, edges: allEdges, ranges };
}
