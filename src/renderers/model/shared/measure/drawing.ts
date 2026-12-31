import type { Vec3 } from '../camera';
import { formatLength, formatMeasured } from '../lengths';
import type { ModelView } from '../ModelView';
import { closest, outerEdge, rimPoint, sideLength, type Box, type Round } from './automatic';
import { between, valuesOf, type Item } from './items';
import { add } from './space';

interface Point {
  x: number;
  y: number;
}

/** What is drawn over the model. */
export interface Picture {
  box: Box | null;
  rounds: readonly Round[];
  picks: readonly Item[];
  hover: Item | null;
}

/** How far a dimension line is from what it measures, in CSS pixels. */
const OFFSET = 26;
const LABEL_HEIGHT = 22;

const n = (value: number) => value.toFixed(1);
const move = ({ x, y }: Point) => `M${n(x)} ${n(y)}`;
const line = ({ x, y }: Point) => `L${n(x)} ${n(y)}`;

/** Draws the dimensions as SVG, and their numbers as labels that do not cover each other. All of it is numbers. */
export class Sheet {
  private shapes = '';
  private labels: { x: number; y: number; text: string; look: string }[] = [];

  constructor(private readonly view: ModelView) {}

  private path(d: string, look: string) {
    this.shapes += `<path class="uv-measure-${look}" d="${d}"/>`;
  }

  private label(at: Point, text: string, look: string) {
    this.labels.push({ ...at, text, look });
  }

  /** The end of a line at `to`. */
  private arrow(from: Point, to: Point, look: string) {
    const size = Math.hypot(to.x - from.x, to.y - from.y) || 1;
    const [u, v] = [(to.x - from.x) / size, (to.y - from.y) / size];
    const wing = (side: number) => ({ x: to.x - u * 8 - v * 3 * side, y: to.y - v * 8 + u * 3 * side });
    this.path(`${move(to)}${line(wing(1))}${line(wing(-1))}Z`, `${look} uv-measure-tip`);
  }

  /** A line with arrows between two points, `off` away from them. */
  private span(a: Vec3, b: Vec3, text: string, look: string, off?: (p: Point, q: Point) => Point) {
    const [p, q] = [this.view.project(a), this.view.project(b)];
    const by = off?.(p, q) ?? { x: 0, y: 0 };
    const [from, to] = [p, q].map(({ x, y }) => ({ x: x + by.x, y: y + by.y }));
    if (off) {
      const past = (at: Point): Point => ({ x: at.x + by.x * 1.2, y: at.y + by.y * 1.2 });
      this.path(`${move(p)}${line(past(p))}${move(q)}${line(past(q))}`, `${look} uv-measure-thin`);
    }
    this.path(move(from) + line(to), look);
    if (Math.hypot(to.x - from.x, to.y - from.y) > 22) {
      this.arrow(from, to, look);
      this.arrow(to, from, look);
    }
    this.label({ x: (from.x + to.x) / 2, y: (from.y + to.y) / 2 }, text, look);
  }

  /** A label beside a round thing, with a line to its edge. */
  private callout(round: { center: Vec3; axis: Vec3 }, radius: number, away: Point, text: string, look: string) {
    const { view } = this;
    const center = view.project(round.center);
    let [x, y] = [center.x - away.x, center.y - away.y];
    const size = Math.hypot(x, y);
    if (size < 12) [x, y] = [0.8, -0.6];
    else [x, y] = [x / size, y / size];
    const [o, right, up] = [view.sight(0, 0).from, view.sight(1, 0).from, view.sight(0, 1).from];
    const toward = [0, 1, 2].map((k) => (right[k] - o[k]) * x + (up[k] - o[k]) * y) as Vec3;
    const rim = view.project(rimPoint(round, radius, toward));
    const at = { x: rim.x + x * 34, y: rim.y + y * 34 };
    this.path(move(at) + line(rim), look);
    this.arrow(at, rim, look);
    this.label({ x: at.x + x * (text.length * 3 + 4), y: at.y + y * 9 }, text, look);
  }

  private outline(item: Item, look: string) {
    if (item.lines.length === 0) {
      const { x, y } = this.view.project(item.at);
      this.shapes += `<circle class="uv-measure-${look} uv-measure-dot" cx="${n(x)}" cy="${n(y)}" r="4"/>`;
      return;
    }
    this.path(item.lines.map((points) => points.map((p, i) => (i ? line : move)(this.view.project(p))).join('')).join(''), `${look} uv-measure-outline`);
  }

  /** Away from the middle of the model, square to a line. */
  private outward = (middle: Point) => (p: Point, q: Point): Point => {
    const size = Math.hypot(q.x - p.x, q.y - p.y) || 1;
    const [u, v] = [-(q.y - p.y) / size, (q.x - p.x) / size];
    const side = ((p.x + q.x) / 2 - middle.x) * u + ((p.y + q.y) / 2 - middle.y) * v < 0 ? -OFFSET : OFFSET;
    return { x: u * side, y: v * side };
  };

  private own(item: Item, middle: Point) {
    const [value] = valuesOf(item);
    if (!value) return;
    if (item.kind === 'line') this.span(...item.ends, value.text, 'pick', this.outward(middle));
    else if (item.kind === 'circle' || item.kind === 'arc' || item.kind === 'cylinder') {
      // Of a hole, the ring at the height that was pointed at.
      const at = item.kind === 'cylinder' ? add(item.center, item.axis, [0, 1, 2].reduce((sum, k) => sum + (item.at[k] - item.center[k]) * item.axis[k], 0)) : item.center;
      this.callout({ center: at, axis: item.axis }, item.radius, middle, value.text, 'pick');
    } else {
      const { x, y } = this.view.project(item.at);
      this.shapes += `<circle class="uv-measure-pick uv-measure-dot" cx="${n(x)}" cy="${n(y)}" r="3"/>`;
      this.label({ x, y: y - 20 }, value.text, 'pick');
    }
  }

  /** Moves labels apart that would cover each other. */
  private placeLabels(): string {
    const done: { x: number; y: number; half: number }[] = [];
    return this.labels
      .map(({ x, y, text, look }) => {
        const half = text.length * 3.5 + 9;
        const isFree = (at: number) => done.every((other) => Math.abs(other.x - x) >= other.half + half || Math.abs(other.y - at) >= LABEL_HEIGHT);
        let at = y;
        for (let i = 1; i < 12 && !isFree(at); i++) at = y + (i % 2 ? -1 : 1) * Math.ceil(i / 2) * LABEL_HEIGHT;
        done.push({ x, y: at, half });
        return `<span class="uv-measure-label uv-measure-label-${look}" style="transform:translate(${n(x)}px,${n(at)}px) translate(-50%,-50%)">${text}</span>`;
      })
      .join('');
  }

  draw({ box, rounds, picks, hover }: Picture): { shapes: string; labels: string } {
    const { view } = this;
    this.shapes = '';
    this.labels = [];
    const { width, height } = view.frameSize;
    const middle: Point = box ? view.project(box.middle) : { x: width / 2, y: height / 2 };
    const quiet = picks.length > 0 ? 'quiet' : 'size';
    if (box && picks.length < 2) {
      for (let along = 0; along < 3; along++) {
        const size = sideLength(box, along);
        if (size < 1e-6) continue;
        const [a, b] = outerEdge(box, along, (p) => view.project(p));
        const [p, q] = [view.project(a), view.project(b)];
        if (Math.hypot(q.x - p.x, q.y - p.y) < 28) continue; // it points at the viewer
        this.span(a, b, `${formatLength(size)} mm`, quiet, this.outward(middle));
      }
    }
    if (picks.length === 0) {
      const { back } = view.sight(0, 0);
      for (const round of rounds) this.callout(closest(round, back), round.radius, middle, `${round.count > 1 ? `${round.count} × ` : ''}⌀ ${formatMeasured(2 * round.radius)} mm`, 'size');
    }
    if (hover) this.outline(hover, 'hover');
    for (const item of picks) this.outline(item, 'pick');
    if (picks.length === 1) this.own(picks[0], middle);
    if (picks.length === 2) {
      const { from, to, label } = between(picks[0], picks[1]);
      this.span(from, to, label, 'pick');
      for (const end of [from, to]) {
        const { x, y } = view.project(end);
        this.shapes += `<circle class="uv-measure-pick uv-measure-dot" cx="${n(x)}" cy="${n(y)}" r="3"/>`;
      }
    }
    return { shapes: this.shapes, labels: this.placeLabels() };
  }
}

