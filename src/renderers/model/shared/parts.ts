import type { ModelNode } from './protocol';

/** Children of every node, and the nodes without a parent. */
export function partsTree(nodes: ModelNode[]): { roots: number[]; children: number[][] } {
  const children: number[][] = nodes.map(() => []);
  const roots: number[] = [];
  nodes.forEach(({ parent }, i) => (parent === undefined ? roots : children[parent]).push(i));
  return { roots, children };
}

/** Per node whether it and everything above it is in none of the `hidden`. */
export function shownNodes(nodes: ModelNode[], hidden: ReadonlySet<number>): boolean[] {
  const shown: boolean[] = [];
  nodes.forEach(({ parent }, i) => {
    shown[i] = !hidden.has(i) && (parent === undefined || shown[parent]);
  });
  return shown;
}

/** Per node whether it is `selected` or below it. */
export function selectedNodes(nodes: ModelNode[], selected: number | null): boolean[] {
  const within: boolean[] = [];
  nodes.forEach(({ parent }, i) => {
    within[i] = i === selected || (parent !== undefined && within[parent]);
  });
  return within;
}

/** `node` and everything above it, outermost first. */
export function pathTo(nodes: ModelNode[], node: number): number[] {
  const path: number[] = [];
  for (let at: number | undefined = node; at !== undefined; at = nodes[at].parent) path.unshift(at);
  return path;
}
