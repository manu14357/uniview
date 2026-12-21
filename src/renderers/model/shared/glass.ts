import { VERTEX_STRIDE, type MeshRange, type ModelBlock } from './protocol';

/** Where a vertex holds how solid its colour is. */
const ALPHA = 19;

/** Whether one can see through a colour with this alpha. 0 stands for the colour of parts without one. */
export const isGlass = (alpha: number) => alpha > 0 && alpha < 253;

const known = new WeakMap<ModelBlock, ReadonlySet<number>>();

/** Those meshes of a block, by where their indices start, that have faces one can see through. */
export function glassMeshes(block: ModelBlock, meshes: readonly MeshRange[]): ReadonlySet<number> {
  const before = known.get(block);
  if (before) return before;
  const found = new Set<number>();
  known.set(block, found);
  const { vertices, indices } = block;
  let hasGlass = false;
  for (let at = ALPHA; at < vertices.length && !hasGlass; at += VERTEX_STRIDE) hasGlass = isGlass(vertices[at]);
  if (!hasGlass) return found;
  for (const [first, count] of meshes) {
    for (let i = first; i < first + count; i++) {
      if (!isGlass(vertices[indices[i] * VERTEX_STRIDE + ALPHA])) continue;
      found.add(first);
      break;
    }
  }
  return found;
}
