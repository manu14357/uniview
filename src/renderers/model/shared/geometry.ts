import { DrawList } from './drawList';
import { VERTEX_STRIDE, type MeshRange, type ModelBlock } from './protocol';
import type { SimpleBlock } from './simplify';

/** Where a vertex says of which mesh it is; see {@link Pool.marks}. */
export const MESH_ATTRIBUTE = 3;
/** Smaller blocks share their buffers up to so many bytes: an assembly can have thousands, one per file. */
const POOL = 2 << 20;
/** Numbers of meshes have two bytes at most. */
const MOST_MESHES = 65536;

/** Arrays on the GPU: faces, and edges. */
export interface Arrays {
  faces: DrawList;
  lines: DrawList;
  buffers: WebGLBuffer[];
}

/** The geometry of some blocks in the same buffers. */
export interface Pool extends Arrays {
  /** The buffers with its vertices and its edge points. */
  corners: readonly [vertices: WebGLBuffer, points: WebGLBuffer];
  /**
   * The number of its mesh in the pool for each vertex and each edge point: then
   * many meshes can be drawn with one call. Made after the model is shown, and
   * not for a single mesh: it has number 0, as vertices without marks.
   */
  marks: readonly [vertices: WebGLBuffer, points: WebGLBuffer] | null;
  /** How many meshes it has. */
  meshes: number;
  blocks: readonly ModelBlock[];
  /** The meshes of each block. */
  meshesIn: readonly (readonly MeshRange[])[];
}

/** Where a block is in its pool: its first mesh, vertex, index and edge point. */
export interface Place {
  pool: Pool;
  mesh: number;
  vertex: number;
  index: number;
  point: number;
}

const bytesOf = ({ vertices, indices, edges }: ModelBlock) => vertices.byteLength + indices.byteLength + edges.byteLength;

/** Blocks that go into the same buffers, in the order they are drawn in. */
export function pooled(blocks: Iterable<ModelBlock>, meshesIn: (block: ModelBlock) => number): ModelBlock[][] {
  const pools: ModelBlock[][] = [];
  let [bytes, meshes] = [Infinity, 0];
  for (const block of blocks) {
    const [size, count] = [bytesOf(block), meshesIn(block)];
    if (bytes + size > POOL || meshes + count > MOST_MESHES) {
      pools.push([]);
      bytes = meshes = 0;
    }
    pools[pools.length - 1].push(block);
    bytes += size;
    meshes += count;
  }
  return pools;
}

/** Puts the number of each mesh of a block at its vertices and edge points. */
export function markMeshes(
  { indices }: ModelBlock,
  meshes: readonly MeshRange[],
  { mesh, vertex, point }: Omit<Place, 'pool'>,
  ofVertices: Uint8Array | Uint16Array,
  ofPoints: Uint8Array | Uint16Array,
): void {
  meshes.forEach(([first, count, firstPoint, points], i) => {
    ofPoints.fill(mesh + i, point + firstPoint, point + firstPoint + points);
    // The vertices of a mesh are next to each other and are its own.
    if (count === 0) return;
    let low = indices[first];
    let high = low;
    for (let k = first + 1; k < first + count; k++) {
      const index = indices[k];
      if (index < low) low = index;
      else if (index > high) high = index;
    }
    ofVertices.fill(mesh + i, vertex + low, vertex + high + 1);
  });
}

type Numbers = Uint8Array<ArrayBuffer> | Uint16Array<ArrayBuffer> | Uint32Array<ArrayBuffer> | Float32Array<ArrayBuffer>;

/** Indices that count from another vertex. */
function raised(indices: Uint32Array<ArrayBuffer>, by: number): Uint32Array<ArrayBuffer> {
  if (by === 0) return indices;
  const out = new Uint32Array(indices.length);
  for (let i = 0; i < out.length; i++) out[i] = indices[i] + by;
  return out;
}

/** The geometry of a model on the GPU. */
export class Geometry {
  private readonly places = new Map<ModelBlock, Place>();

  constructor(private readonly gl: WebGL2RenderingContext) {}

  /** Not there if another model is shown by now. */
  placeOf(block: ModelBlock): Place | undefined {
    return this.places.get(block);
  }

  /** Uploads the blocks that are not there yet, and drops those of other models. */
  keep(blocks: ReadonlySet<ModelBlock>, meshesOf: (block: ModelBlock) => readonly MeshRange[]): void {
    for (const pool of new Set([...this.places.values()].map((place) => place.pool))) {
      if (pool.blocks.every((block) => blocks.has(block))) continue;
      this.release(pool);
      for (const block of pool.blocks) this.places.delete(block);
    }
    const added = [...blocks].filter((block) => !this.places.has(block));
    for (const pool of pooled(added, (block) => meshesOf(block).length)) this.addPool(pool, meshesOf);
  }

  /** The GPU has lost it. */
  forget(): void {
    this.places.clear();
  }

  private addPool(blocks: readonly ModelBlock[], meshesOf: (block: ModelBlock) => readonly MeshRange[]) {
    const { gl } = this;
    const next = { mesh: 0, vertex: 0, index: 0, point: 0 };
    const places = blocks.map((block) => {
      const place = { ...next };
      next.mesh += meshesOf(block).length;
      next.vertex += block.vertices.length / VERTEX_STRIDE;
      next.index += block.indices.length;
      next.point += block.edges.length / 3;
      return place;
    });
    const corners = [
      this.buffer(gl.ARRAY_BUFFER, blocks.map(({ vertices }) => vertices)),
      this.buffer(gl.ARRAY_BUFFER, blocks.map(({ edges }) => edges)),
    ] as const;
    const faces = this.array(corners, 0);
    const indices = this.buffer(gl.ELEMENT_ARRAY_BUFFER, blocks.map((block, i) => raised(block.indices, places[i].vertex)));
    const lines = this.array(corners, 1);
    gl.bindVertexArray(null);
    const pool: Pool = {
      faces: new DrawList(faces, gl.TRIANGLES, true),
      lines: new DrawList(lines, gl.LINES, false),
      buffers: [...corners, indices],
      corners,
      marks: null,
      meshes: next.mesh,
      blocks,
      meshesIn: blocks.map(meshesOf),
    };
    blocks.forEach((block, i) => this.places.set(block, { ...places[i], pool }));
  }

  /** Marks the vertices of a pool that has none yet. False when all have them. */
  markNext(): boolean {
    for (const { pool } of this.places.values()) {
      if (pool.faces.isMarked) continue;
      this.mark(pool);
      return true;
    }
    return false;
  }

  private mark(pool: Pool) {
    const { gl } = this;
    if (pool.meshes === 1) {
      this.useMarks(pool, pool);
      return;
    }
    const Numbers = pool.meshes > 256 ? Uint16Array : Uint8Array;
    const places = pool.blocks.map((block) => this.places.get(block)!);
    const end = places[places.length - 1];
    const last = pool.blocks[places.length - 1];
    const ofVertices = new Numbers(end.vertex + last.vertices.length / VERTEX_STRIDE);
    const ofPoints = new Numbers(end.point + last.edges.length / 3);
    pool.blocks.forEach((block, i) => markMeshes(block, pool.meshesIn[i], places[i], ofVertices, ofPoints));
    const marks = [this.buffer(gl.ARRAY_BUFFER, [ofVertices]), this.buffer(gl.ARRAY_BUFFER, [ofPoints])] as const;
    pool.marks = marks;
    pool.buffers.push(...marks);
    this.useMarks(pool, pool);
    gl.bindVertexArray(null);
  }

  /** Gives arrays with the vertices of a pool its marks. */
  private useMarks({ faces, lines }: Pick<Arrays, 'faces' | 'lines'>, { marks, meshes }: Pool) {
    const { gl } = this;
    [faces, lines].forEach((list, part) => {
      list.isMarked = true;
      if (!marks) return;
      gl.bindVertexArray(list.array);
      gl.bindBuffer(gl.ARRAY_BUFFER, marks[part]);
      gl.enableVertexAttribArray(MESH_ATTRIBUTE);
      gl.vertexAttribIPointer(MESH_ATTRIBUTE, 1, meshes > 256 ? gl.UNSIGNED_SHORT : gl.UNSIGNED_BYTE, 0, 0);
    });
  }

  /** Other faces and edges with the vertices of a pool. `simple` has them for each of its blocks. */
  addSimple(pool: Pool, simple: readonly Pick<SimpleBlock, 'indices' | 'edges'>[]): Arrays {
    const { gl } = this;
    if (!pool.faces.isMarked) this.mark(pool);
    const places = pool.blocks.map((block) => this.places.get(block)!);
    const faces = this.array(pool.corners, 0);
    const indices = this.buffer(gl.ELEMENT_ARRAY_BUFFER, simple.map((block, i) => raised(block.indices, places[i].vertex)));
    const lines = this.array(pool.corners, 1);
    const edges = this.buffer(gl.ELEMENT_ARRAY_BUFFER, simple.map((block, i) => raised(block.edges, places[i].point)));
    const lists = { faces: new DrawList(faces, gl.TRIANGLES, true), lines: new DrawList(lines, gl.LINES, true) };
    this.useMarks(lists, pool);
    gl.bindVertexArray(null);
    return { ...lists, buffers: [indices, edges] }; // the vertices stay with the pool
  }

  release({ faces, lines, buffers }: Arrays): void {
    this.gl.deleteVertexArray(faces.array);
    this.gl.deleteVertexArray(lines.array);
    for (const buffer of buffers) this.gl.deleteBuffer(buffer);
  }

  /** One buffer with all of these, one after the other. */
  private buffer(target: number, data: readonly Numbers[]): WebGLBuffer {
    const { gl } = this;
    const buffer = gl.createBuffer()!;
    gl.bindBuffer(target, buffer);
    if (data.length === 1) {
      gl.bufferData(target, data[0], gl.STATIC_DRAW);
      return buffer;
    }
    gl.bufferData(target, data.reduce((sum, { byteLength }) => sum + byteLength, 0), gl.STATIC_DRAW);
    let at = 0;
    for (const part of data) {
      gl.bufferSubData(target, at, part);
      at += part.byteLength;
    }
    return buffer;
  }

  /** An array for the faces (0) or the edges (1) of a pool, which stays bound. */
  private array(corners: Pool['corners'], part: 0 | 1): WebGLVertexArrayObject {
    const { gl } = this;
    const array = gl.createVertexArray()!;
    gl.bindVertexArray(array);
    gl.bindBuffer(gl.ARRAY_BUFFER, corners[part]);
    gl.enableVertexAttribArray(0);
    if (part === 0) {
      gl.vertexAttribPointer(0, 3, gl.FLOAT, false, VERTEX_STRIDE, 0);
      gl.enableVertexAttribArray(1);
      gl.vertexAttribPointer(1, 4, gl.BYTE, true, VERTEX_STRIDE, 12);
      gl.enableVertexAttribArray(2);
      gl.vertexAttribPointer(2, 4, gl.UNSIGNED_BYTE, true, VERTEX_STRIDE, 16);
    } else gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 12, 0);
    return array;
  }
}
