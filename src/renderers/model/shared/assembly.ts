import { LINK_SIZE, MATRIX_SIZE, type MeshRange, type ModelBlock, type ModelNode, type ModelScene } from './protocol';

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
 * their names without folders and gives null for a file that is not there. At
 * most `atOnce` are read at a time. `onPart` gets each as soon as it is there.
 */
export async function readParts(
  scene: ModelScene,
  read: (file: string, path: string) => Promise<ModelScene | null>,
  atOnce: number,
  onProgress?: (done: number, known: number) => void,
  onPart?: (file: string, part: ModelScene) => void,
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
          onPart?.(file, part);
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

/** Alpha 0 stands for no colour. */
const seeThrough = (color: number) => color >>> 24 > 0 && color >>> 24 < 253;

/** Placed meshes with the box around those that can be seen. */
class Placed {
  readonly blocks: ModelBlock[] = [];
  readonly meshes: MeshRange[] = [];
  private readonly matrices: number[] = [];
  private readonly links: number[] = [];
  private readonly low = [Infinity, Infinity, Infinity];
  private readonly high = [-Infinity, -Infinity, -Infinity];
  private transparent = false;

  /** Adds the geometry of a scene and gives the number of its first mesh. */
  addMeshes({ info, blocks }: ModelScene): number {
    const base = this.meshes.length;
    const firstBlock = this.blocks.length;
    this.blocks.push(...blocks);
    for (const mesh of info.meshes) {
      const own = [...mesh] as MeshRange;
      own[7] += firstBlock;
      this.meshes.push(own);
    }
    this.transparent ||= info.transparent;
    return base;
  }

  /** Places the meshes of a scene, where `at` puts the scene. */
  place(
    { info, links, matrices }: ModelScene,
    at: Placement,
    base: number,
    nodeOf: (node: number) => number,
    isShown: (node: number) => boolean,
    tint = 0,
  ): void {
    const origin = centerOf(info.bounds);
    const { low, high } = this;
    for (let i = 0; i * LINK_SIZE < links.length; i++) {
      const [mesh, inner, color] = links.subarray(i * LINK_SIZE, (i + 1) * LINK_SIZE);
      const local = Array.from(matrices.subarray(i * MATRIX_SIZE, (i + 1) * MATRIX_SIZE));
      origin.forEach((value, k) => (local[4 * k + 3] += value));
      const world = at === IDENTITY ? local : compose(at, local);
      const node = nodeOf(inner);
      this.matrices.push(...world);
      this.links.push(mesh + base, node, tint || color);
      this.transparent ||= seeThrough(tint || color);
      if (!isShown(node)) continue;
      const [, , , , x, y, z] = info.meshes[mesh];
      for (let k = 0; k < 3; k++) {
        const center = world[4 * k + 3];
        const reach = Math.abs(world[4 * k]) * x + Math.abs(world[4 * k + 1]) * y + Math.abs(world[4 * k + 2]) * z;
        low[k] = Math.min(low[k], center - reach);
        high[k] = Math.max(high[k], center + reach);
      }
    }
  }

  /** The scene so far. Its geometry is shared with the next one. */
  scene(root: ModelScene['info'], nodes: ModelNode[], notes: string[]): ModelScene {
    const { low, high } = this;
    const bounds = low[0] <= high[0] ? ([...low, ...high] as ModelScene['info']['bounds']) : root.bounds;
    const origin = centerOf(bounds);
    const matrices = new Float32Array(this.matrices.length);
    for (let i = 0; i < matrices.length; i++) {
      matrices[i] = i % 4 === 3 ? this.matrices[i] - origin[((i - 3) / 4) % 3] : this.matrices[i];
    }
    return {
      info: { ...root, transparent: this.transparent, bounds, notes, meshes: [...this.meshes], nodes },
      blocks: [...this.blocks],
      matrices,
      links: new Uint32Array(this.links),
    };
  }
}

/** Where an assembly has a part from another file. */
interface Gap {
  node: number;
  placement: Placement;
  color: number;
  /** The files it is in. One that is in itself would have no end. */
  open: ReadonlySet<ModelScene>;
}

/**
 * An assembly that grows with every part that is read. The numbers of its
 * nodes stay the same while it does.
 */
export class Assembly {
  private readonly placed = new Placed();
  private readonly nodes: ModelNode[] = [];
  private readonly shown: boolean[] = [];
  private readonly gaps = new Map<string, Gap[]>();
  private readonly parts = new Map<string, { part: ModelScene; base: number }>();
  private readonly notes: string[];

  constructor(private readonly root: ModelScene) {
    this.notes = [...root.info.notes];
    this.place(root, this.placed.addMeshes(root), { node: -1, placement: IDENTITY, color: 0, open: new Set([root]) });
  }

  add(file: string, part: ModelScene): void {
    const key = fileKey(file);
    if (this.parts.has(key)) return;
    const base = this.placed.addMeshes(part);
    this.parts.set(key, { part, base });
    this.notes.push(...part.info.notes.map((note) => `${file}: ${note}`));
    const gaps = this.gaps.get(key) ?? [];
    this.gaps.delete(key);
    for (const gap of gaps) this.fill(gap, part, base);
  }

  note(text: string): void {
    this.notes.push(text);
  }

  scene(): ModelScene {
    return this.placed.scene(this.root.info, [...this.nodes], [...this.notes]);
  }

  private fill(gap: Gap, part: ModelScene, base: number) {
    if (gap.open.has(part) || this.nodes.length >= MAX_NODES) return;
    const { missing: _file, placement: _at, color: _color, ...node } = this.nodes[gap.node];
    this.nodes[gap.node] = node;
    this.place(part, base, { ...gap, open: new Set(gap.open).add(part) });
  }

  private place(scene: ModelScene, base: number, { node: owner, placement: at, color: tint, open }: Gap) {
    const { nodes, shown } = this;
    const roots = scene.info.nodes.filter((node) => node.parent === undefined);
    // A part's only root is the part itself.
    const same = owner >= 0 && roots.length === 1 && !roots[0].hidden && !roots[0].missing;
    const index: number[] = [];
    const gaps: [string, Gap][] = [];
    for (const node of scene.info.nodes) {
      if (same && node.parent === undefined) {
        index.push(owner);
        continue;
      }
      const parent = node.parent === undefined ? owner : index[node.parent];
      const number = nodes.length;
      index.push(number);
      const { parent: _parent, ...added } = node;
      nodes.push(parent < 0 ? added : { ...added, parent });
      shown.push(!node.hidden && (parent < 0 || shown[parent]));
      if (node.missing === undefined) continue;
      const placement = compose(at, node.placement ?? IDENTITY);
      nodes[number].placement = placement;
      gaps.push([fileKey(node.missing), { node: number, placement, color: tint || node.color || 0, open }]);
    }
    this.placed.place(scene, at, base, (node) => index[node], (node) => shown[node], tint);
    for (const [key, gap] of gaps) {
      const known = this.parts.get(key);
      if (known) this.fill(gap, known.part, known.base);
      else if (this.gaps.has(key)) this.gaps.get(key)!.push(gap);
      else this.gaps.set(key, [gap]);
    }
  }
}

/** The scene with its missing parts filled in from `parts`, by {@link fileKey}. */
export function mergeParts(root: ModelScene, parts: ReadonlyMap<string, ModelScene>): ModelScene {
  const assembly = new Assembly(root);
  for (const [file, part] of parts) assembly.add(file, part);
  return assembly.scene();
}

/** One scene of the shares that several workers drew. The first has the nodes of all. */
export function joinShares(shares: ModelScene[]): ModelScene {
  const { info } = shares[0];
  const placed = new Placed();
  const shown: boolean[] = [];
  for (const { hidden, parent } of info.nodes) shown.push(!hidden && (parent === undefined || shown[parent]));
  const anyShown = shown.includes(true);
  let refused = 0;
  let drawn = 0;
  for (const share of shares) {
    placed.place(share, IDENTITY, placed.addMeshes(share), (node) => node, (node) => shown[node] || !anyShown);
    refused += share.info.surfaces?.[0] ?? 0;
    drawn += share.info.surfaces?.[1] ?? 0;
  }
  const notes = [...info.notes];
  if (refused > 0) notes.unshift(`${refused} of ${refused + drawn} surfaces could not be drawn.`);
  const { surfaces: _surfaces, ...rest } = info;
  return placed.scene(rest, info.nodes, notes);
}
