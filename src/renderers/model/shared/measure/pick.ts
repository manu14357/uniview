import type { ModelScene } from '../protocol';
import type { Vec3 } from '../camera';
import type { Found, ModelView } from '../ModelView';
import { edgesOf, type Edge } from './edges';
import { Faces } from './faces';
import { edgeItem, faceItem, nearestOn, type Item } from './items';
import { inverse, placed, turned, type Matrix } from './space';

/** An edge can be this far from the pointer, in CSS pixels, and a corner this far. */
const EDGE_REACH = 8;
const CORNER_REACH = 7;
/** With more edge points than this, a part takes too long to look through at every move of the mouse. */
const MOST_WHILE_MOVING = 80_000;

/** Finds what of a model somebody points at. Edges and faces are only worked out for the parts that were pointed at. */
export class Picker {
  private readonly edges = new Map<number, readonly Edge[]>();
  private readonly faces = new Map<number, Faces>();

  constructor(
    private readonly view: ModelView,
    private readonly scene: ModelScene,
  ) {}

  edgesOf = (mesh: number): readonly Edge[] => {
    let edges = this.edges.get(mesh);
    if (!edges) {
      const range = this.scene.info.meshes[mesh];
      const block = this.scene.blocks[range[7]];
      edges = block ? edgesOf(block, range) : [];
      this.edges.set(mesh, edges);
    }
    return edges;
  };

  /** `isMoving` leaves out what takes long. */
  at(x: number, y: number, isMoving = false): Item | null {
    const { view, scene } = this;
    let found = view.find(x, y);
    // Beside an outer edge there is nothing, but the edge is meant.
    for (const [dx, dy] of [[-5, 0], [5, 0], [0, -5], [0, 5]]) found ??= view.find(x + dx, y + dy);
    if (!found) return null;
    const range = scene.info.meshes[found.mesh];
    if (isMoving && range[3] > MOST_WHILE_MOVING) return null;
    return this.edgeAt(found, x, y) ?? this.faceAt(found, isMoving && range[1] > 3 * MOST_WHILE_MOVING);
  }

  private edgeAt({ mesh, matrix, at }: Found, x: number, y: number): Item | null {
    const { view } = this;
    const { scale } = view.frameSize;
    // The way from the space of the mesh to the screen is the same for all points.
    const origin = view.project(placed(matrix, [0, 0, 0]));
    const axes = ([[1, 0, 0], [0, 1, 0], [0, 0, 1]] as Vec3[]).map((axis) => {
      const { x, y, near } = view.project(placed(matrix, axis));
      return [x - origin.x, y - origin.y, near - origin.near];
    });
    const [[ax, ay, az], [bx, by, bz], [cx, cy, cz]] = axes;
    const behind = view.project(at).near - 12 / scale;
    let best: { edge: Edge; a: Vec3; b: Vec3 } | null = null;
    let closest = EDGE_REACH;
    for (const edge of this.edgesOf(mesh)) {
      for (const line of edge.lines) {
        let px = 0;
        let py = 0;
        let pz = 0;
        for (let i = 0; i < line.length; i++) {
          const [u, v, w] = line[i];
          const qx = origin.x + ax * u + bx * v + cx * w - x;
          const qy = origin.y + ay * u + by * v + cy * w - y;
          const qz = origin.near + az * u + bz * v + cz * w;
          if (i > 0) {
            const [dx, dy] = [qx - px, qy - py];
            const size = dx * dx + dy * dy;
            const t = size > 0 ? Math.min(Math.max(-(px * dx + py * dy) / size, 0), 1) : 0;
            const off = Math.hypot(px + dx * t, py + dy * t);
            // One on the far side of the part is not meant.
            if (off < closest && pz + (qz - pz) * t >= behind) {
              closest = off;
              best = { edge, a: line[i - 1], b: line[i] };
            }
          }
          [px, py, pz] = [qx, qy, qz];
        }
      }
    }
    if (!best) return null;
    const { edge } = best;
    if (edge.kind !== 'circle') {
      for (const end of edge.ends) {
        const corner = placed(matrix, end);
        const on = view.project(corner);
        if (Math.hypot(on.x - x, on.y - y) <= CORNER_REACH) return { kind: 'point', at: corner, lines: [] };
      }
    }
    const { from, back } = view.sight(x, y);
    return edgeItem(edge, matrix, nearestOn(placed(matrix, best.a), placed(matrix, best.b), from, back));
  }

  private faceAt({ mesh, matrix, at }: Found, isTooMuch: boolean): Item | null {
    if (isTooMuch) return null;
    const range = this.scene.info.meshes[mesh];
    let faces = this.faces.get(mesh);
    if (!faces) this.faces.set(mesh, (faces = new Faces(this.scene.blocks[range[7]], range)));
    const back: Matrix = inverse(matrix);
    const face = faces.at(placed(back, at), turned(back, this.view.sight(0, 0).back));
    return face && faceItem(face, matrix, at);
  }
}
