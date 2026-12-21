import { LINK_SIZE, MATRIX_SIZE, type ModelScene } from './protocol';

/** Per node whether it is `node` or in it, without what is hidden there. */
function shownWithin({ nodes }: ModelScene['info'], node: number): boolean[] {
  const within: boolean[] = [];
  nodes.forEach(({ parent, hidden }, i) => {
    within[i] = i === node || (parent !== undefined && within[parent] && !hidden);
  });
  return within;
}

/** The numbers of the placed meshes that these nodes have. */
function placedIn({ links }: ModelScene, within: readonly boolean[]): number[] {
  const found: number[] = [];
  for (let i = 0; i * LINK_SIZE < links.length; i++) if (within[links[i * LINK_SIZE + 1]]) found.push(i);
  return found;
}

/**
 * One node of a scene, with all that is in it, as a scene around its own
 * centre. It has the geometry, the meshes and the nodes of the whole one, but
 * places only its own. `null` when that is nothing, or all there is.
 */
export function partScene(scene: ModelScene, node: number): ModelScene | null {
  const { info, matrices, links } = scene;
  const within = shownWithin(info, node);
  const wanted = placedIn(scene, within);
  if (wanted.length === 0 || wanted.length * LINK_SIZE === links.length) return null;

  const box = boxOf(scene, within)!;
  const middle = [0, 1, 2].map((k) => (box[k] + box[k + 3]) / 2);
  const origin = [0, 1, 2].map((k) => (info.bounds[k] + info.bounds[k + 3]) / 2);
  const placed = new Float32Array(wanted.length * MATRIX_SIZE);
  const linked = new Uint32Array(wanted.length * LINK_SIZE);
  wanted.forEach((link, i) => {
    placed.set(matrices.subarray(link * MATRIX_SIZE, (link + 1) * MATRIX_SIZE), i * MATRIX_SIZE);
    for (let k = 0; k < 3; k++) placed[i * MATRIX_SIZE + 4 * k + 3] -= middle[k];
    linked.set(links.subarray(link * LINK_SIZE, (link + 1) * LINK_SIZE), i * LINK_SIZE);
  });
  return {
    ...scene,
    info: { ...info, bounds: box.map((v, k) => v + origin[k % 3]) as ModelScene['info']['bounds'], notes: [] },
    matrices: placed,
    links: linked,
  };
}

/**
 * The assembly that a node is in: the closest one with more in it than the
 * node, as files often have several levels around a single part. None when
 * that is the whole model.
 */
export function outerOf(scene: ModelScene, node: number): number | null {
  const { nodes } = scene.info;
  const own = placedIn(scene, shownWithin(scene.info, node)).length;
  for (let at = nodes[node]?.parent; at !== undefined; at = nodes[at].parent) {
    const count = placedIn(scene, shownWithin(scene.info, at)).length;
    if (count * LINK_SIZE === scene.links.length) return null;
    if (count > own) return at;
  }
  return null;
}

/** The box around the meshes of some nodes, around the centre of the scene: lowest x, y, z, and highest. */
export function boxOf({ info, matrices, links }: ModelScene, isWanted: readonly boolean[]): number[] | null {
  const box = [Infinity, Infinity, Infinity, -Infinity, -Infinity, -Infinity];
  for (let i = 0; i * LINK_SIZE < links.length; i++) {
    if (!isWanted[links[i * LINK_SIZE + 1]]) continue;
    const half = info.meshes[links[i * LINK_SIZE]];
    for (let k = 0; k < 3; k++) {
      const at = i * MATRIX_SIZE + 4 * k;
      const reach =
        Math.abs(matrices[at]) * half[4] + Math.abs(matrices[at + 1]) * half[5] + Math.abs(matrices[at + 2]) * half[6];
      box[k] = Math.min(box[k], matrices[at + 3] - reach);
      box[k + 3] = Math.max(box[k + 3], matrices[at + 3] + reach);
    }
  }
  return box[0] <= box[3] ? box : null;
}
