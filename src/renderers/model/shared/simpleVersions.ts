import { simplifyModelBlock } from './modelClient';
import { type MeshRange, type ModelBlock, type ModelScene } from './protocol';
import { AS_BEFORE, CELLS, type SimpleRange } from './simplify';

/** Blocks that workers simplify at the same time. */
const AT_ONCE = 4;
/** On the screen, a corner of a simple version is off by about so many pixels at most. */
const MOST_ERROR = 1.25;

/** A block of geometry on the GPU. */
export interface Uploaded {
  faces: WebGLVertexArrayObject;
  lines: WebGLVertexArrayObject;
  buffers: WebGLBuffer[];
}

interface Versions extends Uploaded {
  ranges: SimpleRange[][];
}

/** What to draw of a mesh: from where on, how much, and of which arrays. */
export type Version = [start: number, count: number, array: WebGLVertexArrayObject];

/**
 * Simple versions of the meshes of a large model. While the user moves it, small
 * parts are drawn with them: all parts then stay on the screen, and the GPU
 * still keeps up. Workers make them after the model is shown.
 */
export class SimpleVersions {
  private readonly blocks = new Map<ModelBlock, Versions>();
  private run = 0;

  constructor(
    /** Puts indices for the vertices of a block, and edges, on the GPU. */
    private readonly upload: (block: ModelBlock, indices: Uint32Array, edges: Float32Array) => Uploaded,
    private readonly release: (uploaded: Uploaded) => void,
  ) {}

  /** Makes those for the blocks of a scene, first where they save most. */
  make({ blocks, info }: ModelScene, placed: (mesh: number) => number, done: () => void): void {
    const run = ++this.run;
    const meshes = new Map<number, MeshRange[]>();
    const triangles = new Map<number, number>();
    info.meshes.forEach((mesh, i) => {
      const block = mesh[7];
      if (!meshes.has(block)) meshes.set(block, []);
      meshes.get(block)!.push(mesh);
      triangles.set(block, (triangles.get(block) ?? 0) + mesh[1] * placed(i));
    });
    const waiting = [...meshes.keys()]
      .filter((block) => blocks[block] && !this.blocks.has(blocks[block]))
      .sort((a, b) => triangles.get(a)! - triangles.get(b)!);
    const next = async (): Promise<void> => {
      const number = waiting.pop();
      if (number === undefined || run !== this.run) return;
      const block = blocks[number];
      const { indices, edges, ranges } = await simplifyModelBlock(block, meshes.get(number)!);
      if (run !== this.run) return;
      this.blocks.set(block, { ...this.upload(block, indices, edges), ranges });
      return next();
    };
    // Without them, everything is drawn as it is.
    void Promise.all(Array.from({ length: AT_ONCE }, next)).then(
      () => run === this.run && done(),
      () => undefined,
    );
  }

  /**
   * The simplest version of a mesh that looks the same at so many pixels, if
   * there is one. `mesh` is its number in the block; `part` is 0 for faces, 2 for edges.
   */
  find(block: ModelBlock, mesh: number, pixels: number, part: 0 | 2): Version | null {
    const versions = this.blocks.get(block);
    if (!versions) return null;
    const ranges = versions.ranges[mesh];
    for (let i = CELLS.length - 1; i >= 0; i--) {
      if (pixels <= CELLS[i] * MOST_ERROR && ranges[i][part + 1] !== AS_BEFORE) {
        return [ranges[i][part], ranges[i][part + 1], part === 0 ? versions.faces : versions.lines];
      }
    }
    return null;
  }

  /** Whether all of these blocks have them. */
  areReady(blocks: readonly ModelBlock[]): boolean {
    return blocks.every((block) => this.blocks.has(block));
  }

  /** Drops those of blocks that are not shown any more. */
  keep(blocks: ReadonlySet<ModelBlock>): void {
    this.run++;
    for (const [block, versions] of this.blocks) {
      if (blocks.has(block)) continue;
      this.release(versions);
      this.blocks.delete(block);
    }
  }

  /** The GPU has lost them. */
  forget(): void {
    this.run++;
    this.blocks.clear();
  }
}
