import { LINK_SIZE, MATRIX_SIZE, VERTEX_STRIDE, type ModelNode, type ModelScene } from './protocol';

/** An assembly that repeats itself would otherwise grow without end. */
const MAX_NODES = 200_000;

/** The name of a file without its folders, which are often those of another computer. */
export function baseName(file: string): string {
  return file.slice(Math.max(file.lastIndexOf('/'), file.lastIndexOf('\\')) + 1);
}

/** One name for a file however the assembly spells it. */
export function fileKey(file: string): string {
  return baseName(file).toLowerCase();
}

/**
 * Reads the files a scene refers to, and those they refer to. `read` is given
 * their names without folders and gives null for a file that is not there. At most `atOnce` are read at a time.
 */
export async function readParts(
  scene: ModelScene,
  read: (file: string, path: string) => Promise<ModelScene | null>,
  atOnce: number,
  onProgress?: (done: number, known: number) => void,
): Promise<Map<string, ModelScene>> {
  const parts = new Map<string, ModelScene>();
  const known = new Set<string>();
  /** Names without folders, and the paths the assemblies give. */
  const waiting: { file: string; path: string }[] = [];
  const find = ({ info }: ModelScene) => {
    for (const { missing } of info.nodes) {
      if (!missing || known.has(fileKey(missing))) continue;
      known.add(fileKey(missing));
      waiting.push({ file: baseName(missing), path: missing });
    }
  };
  find(scene);
  let done = 0;
  const running = new Set<Promise<void>>();
  while (waiting.length > 0 || running.size > 0) {
    while (waiting.length > 0 && running.size < atOnce) {
      const { file, path } = waiting.shift()!;
      const job: Promise<void> = read(file, path).then((part) => {
        if (part) {
          parts.set(fileKey(file), part);
          find(part);
        }
        running.delete(job);
        onProgress?.(++done, known.size);
      });
      running.add(job);
    }
    await Promise.race(running);
  }
  return parts;
}

type Placement = ArrayLike<number>;
const IDENTITY: Placement = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0];

/** `a` after `b`, both 3x4 and row by row. */
function compose(a: Placement, b: Placement): number[] {
  const out: number[] = [];
  for (let r = 0; r < 12; r += 4) {
    for (let c = 0; c < 4; c++) {
      out.push(a[r] * b[c] + a[r + 1] * b[4 + c] + a[r + 2] * b[8 + c] + (c === 3 ? a[r + 3] : 0));
    }
  }
  return out;
}

function centerOf([x0, y0, z0, x1, y1, z1]: ModelScene['info']['bounds']): [number, number, number] {
  return [(x0 + x1) / 2, (y0 + y1) / 2, (z0 + z1) / 2];
}

function joined<T extends Uint8Array | Uint32Array | Float32Array>(out: T, arrays: T[]): T {
  let at = 0;
  for (const array of arrays) {
    out.set(array, at);
    at += array.length;
  }
  return out;
}

/** The scene with its missing parts filled in from `parts`, by {@link fileKey}. */
export function mergeParts(root: ModelScene, parts: ReadonlyMap<string, ModelScene>): ModelScene {
  const scenes: ModelScene[] = [];
  const meshBase = new Map<ModelScene, number>();
  const meshes: ModelScene['info']['meshes'] = [];
  const nodes: ModelNode[] = [];
  const shown: boolean[] = [];
  const links: number[] = [];
  const matrices: number[] = [];
  const low = [Infinity, Infinity, Infinity];
  const high = [-Infinity, -Infinity, -Infinity];
  let vertexBytes = 0;
  let indexCount = 0;
  let edgeNumbers = 0;

  const take = (scene: ModelScene): number => {
    const known = meshBase.get(scene);
    if (known !== undefined) return known;
    const base = meshes.length;
    meshBase.set(scene, base);
    scenes.push(scene);
    for (const [index, count, edge, points, ...half] of scene.info.meshes) {
      meshes.push([index + indexCount, count, edge + edgeNumbers / 3, points, ...half]);
    }
    vertexBytes += scene.vertices.length;
    indexCount += scene.indices.length;
    edgeNumbers += scene.edges.length;
    return base;
  };

  const place = (scene: ModelScene, at: Placement, owner: number | undefined, open: ReadonlySet<ModelScene>, tint = 0) => {
    const base = take(scene);
    const roots = scene.info.nodes.filter((node) => node.parent === undefined);
    // A part's only root is the part itself.
    const same = owner !== undefined && roots.length === 1 && !roots[0].hidden && !roots[0].missing;
    const index: number[] = [];
    const inner: [ModelScene, Placement, number, number][] = [];
    for (const node of scene.info.nodes) {
      if (same && node.parent === undefined) {
        index.push(owner);
        continue;
      }
      const { missing, placement, color, ...rest } = node;
      const parent = node.parent === undefined ? owner : index[node.parent];
      const own = nodes.length;
      index.push(own);
      const added: ModelNode = { ...rest, parent };
      if (parent === undefined) delete added.parent;
      nodes.push(added);
      shown.push(!node.hidden && (parent === undefined || shown[parent]));
      if (missing === undefined) continue;
      const world = compose(at, placement ?? IDENTITY);
      const part = parts.get(fileKey(missing));
      if (part && !open.has(part) && nodes.length < MAX_NODES) inner.push([part, world, own, tint || color || 0]);
      else Object.assign(added, { missing, placement: world });
    }
    const origin = centerOf(scene.info.bounds);
    for (let i = 0; i * LINK_SIZE < scene.links.length; i++) {
      const [mesh, node, color] = scene.links.subarray(i * LINK_SIZE, (i + 1) * LINK_SIZE);
      const local = Array.from(scene.matrices.subarray(i * MATRIX_SIZE, (i + 1) * MATRIX_SIZE));
      origin.forEach((value, k) => (local[4 * k + 3] += value));
      const world = compose(at, local);
      matrices.push(...world);
      links.push(mesh + base, index[node], tint || color);
      if (!shown[index[node]]) continue;
      const [, , , , x, y, z] = scene.info.meshes[mesh];
      for (let k = 0; k < 3; k++) {
        const [a, b, c, center] = world.slice(4 * k, 4 * k + 4);
        const reach = Math.abs(a) * x + Math.abs(b) * y + Math.abs(c) * z;
        low[k] = Math.min(low[k], center - reach);
        high[k] = Math.max(high[k], center + reach);
      }
    }
    for (const [part, world, own, color] of inner) place(part, world, own, new Set(open).add(part), color);
  };
  place(root, IDENTITY, undefined, new Set([root]));

  const bounds =
    low[0] <= high[0] ? ([...low, ...high] as ModelScene['info']['bounds']) : root.info.bounds;
  const origin = centerOf(bounds);
  for (let i = 3; i < matrices.length; i += 4) matrices[i] -= origin[((i - 3) / 4) % 3];

  const vertices = joined(new Uint8Array(vertexBytes), scenes.map((s) => s.vertices));
  const indices = new Uint32Array(indexCount);
  let at = 0;
  let firstVertex = 0;
  for (const scene of scenes) {
    for (const index of scene.indices) indices[at++] = index + firstVertex;
    firstVertex += scene.vertices.length / VERTEX_STRIDE;
  }
  // Alpha 0 stands for no colour.
  const seeThrough = (color: number) => color >>> 24 > 0 && color >>> 24 < 253;
  const transparent =
    scenes.some((scene) => scene.info.transparent) || links.some((color, i) => i % LINK_SIZE === 2 && seeThrough(color));
  const notes = [...root.info.notes];
  for (const [file, part] of parts) notes.push(...part.info.notes.map((note) => `${file}: ${note}`));
  return {
    info: { ...root.info, transparent, bounds, notes, meshes, nodes },
    vertices,
    indices,
    edges: joined(new Float32Array(edgeNumbers), scenes.map((s) => s.edges)),
    matrices: new Float32Array(matrices),
    links: new Uint32Array(links),
  };
}
