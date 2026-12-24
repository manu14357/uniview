import type { DrawList } from './drawList';
import type { Arrays, Geometry, Pool } from './geometry';
import { simplifyModelBlock } from './modelClient';
import { meshesByBlock, type ModelBlock, type ModelScene } from './protocol';
import { AS_BEFORE, CELLS, type SimpleBlock, type SimpleRange } from './simplify';

/** Blocks that workers simplify at the same time. */
const AT_ONCE = 4;
/** On the screen, a corner of a simple version is off by about so many pixels at most. */
const MOST_ERROR = 1.25;

interface Versions {
  arrays: Arrays;
  ranges: SimpleRange[][];
  /** Where the numbers of the block start in the arrays: of its faces, and of its edges. */
  starts: [faces: number, edges: number];
}

/** What to draw of a mesh: from where on, how much, and with which list. */
export type Version = [start: number, count: number, list: DrawList];

/**
 * Simple versions of the meshes of a large model. While the user moves it, small
 * parts are drawn with them: all parts then stay on the screen, and the GPU
 * still keeps up. Workers make them after the model is shown.
 */
export class SimpleVersions {
  private readonly blocks = new Map<ModelBlock, Versions>();
  private readonly pools = new Map<Pool, Arrays>();
  private run = 0;

  constructor(private readonly geometry: Pick<Geometry, 'placeOf' | 'addSimple' | 'release'>) {}

  /** Makes those for the blocks of a scene, first where they save most. */
  make({ blocks, info }: ModelScene, placed: (mesh: number) => number, done: () => void): void {
    const run = ++this.run;
    const meshes = meshesByBlock({ blocks, info });
    const triangles = new Float64Array(blocks.length);
    info.meshes.forEach((mesh, i) => (triangles[mesh[7]] += mesh[1] * placed(i)));
    const waiting = [...blocks.keys()]
      .filter((block) => !this.blocks.has(blocks[block]))
      .sort((a, b) => triangles[a] - triangles[b]);
    const made = new Map<ModelBlock, SimpleBlock>();
    const next = async (): Promise<void> => {
      const number = waiting.pop();
      if (number === undefined || run !== this.run) return;
      const block = blocks[number];
      const simple = await simplifyModelBlock(block, meshes[number]);
      if (run !== this.run) return;
      made.set(block, simple);
      this.upload(block, made);
      return next();
    };
    // Without them, everything is drawn as it is.
    void Promise.all(Array.from({ length: AT_ONCE }, next)).then(
      () => run === this.run && done(),
      () => undefined,
    );
  }

  /** Puts those of a pool on the GPU once they are all there. */
  private upload(block: ModelBlock, made: Map<ModelBlock, SimpleBlock>) {
    const pool = this.geometry.placeOf(block)?.pool;
    if (!pool?.blocks.every((other) => made.has(other))) return;
    const simple = pool.blocks.map((other) => made.get(other)!);
    const arrays = this.geometry.addSimple(pool, simple);
    this.pools.set(pool, arrays);
    const starts: Versions['starts'] = [0, 0];
    pool.blocks.forEach((other, i) => {
      const { ranges, indices, edges } = simple[i];
      this.blocks.set(other, { arrays, ranges, starts: [...starts] });
      made.delete(other);
      starts[0] += indices.length;
      starts[1] += edges.length;
    });
  }

  /**
   * The simplest version of a mesh that looks the same at so many pixels, if
   * there is one; with half the pixels, it can be off by twice as much. `mesh` is its number in the block; `part` is 0 for faces, 2 for edges.
   */
  find(block: ModelBlock, mesh: number, pixels: number, part: 0 | 2): Version | null {
    const versions = this.blocks.get(block);
    if (!versions) return null;
    const ranges = versions.ranges[mesh];
    for (let i = CELLS.length - 1; i >= 0; i--) {
      if (pixels <= CELLS[i] * MOST_ERROR && ranges[i][part + 1] !== AS_BEFORE) {
        const { arrays, starts } = versions;
        const start = starts[part === 0 ? 0 : 1] + ranges[i][part];
        return [start, ranges[i][part + 1], part === 0 ? arrays.faces : arrays.lines];
      }
    }
    return null;
  }

  /** Whether all of these blocks have them. */
  areReady(blocks: readonly ModelBlock[]): boolean {
    return blocks.every((block) => this.blocks.has(block));
  }

  /** Drops those of blocks that are not shown any more. Called before their geometry goes. */
  keep(blocks: ReadonlySet<ModelBlock>): void {
    this.run++;
    for (const [pool, arrays] of this.pools) {
      if (pool.blocks.every((block) => blocks.has(block))) continue;
      this.geometry.release(arrays);
      this.pools.delete(pool);
      for (const block of pool.blocks) this.blocks.delete(block);
    }
  }

  /** The GPU has lost them. */
  forget(): void {
    this.run++;
    this.blocks.clear();
    this.pools.clear();
  }
}
