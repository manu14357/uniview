import { plainText } from '../text/measure';
import { rgba } from './colors';
import {
  floatsOf,
  fontsOf,
  isDisplayList,
  matrixAt,
  multiply,
  Op,
  type DisplayList,
  type FontEntry,
  type Matrix,
} from './format';
import { composeLayer, readLayerEffects, reachOf, type LayerEffect } from './layerEffects';
import { readPictureEffects } from './pictureEffects';
import type { PictureSource } from './pictures';
import { makeCanvas, type Context2D } from './surface';

const CAPS: CanvasLineCap[] = ['butt', 'round', 'square'];
const JOINS: CanvasLineJoin[] = ['miter', 'round', 'bevel'];
const RULES: CanvasFillRule[] = ['nonzero', 'evenodd'];

/**
 * Another colour for text and lines that lie on nothing which the list itself
 * has painted; `x` and `y` are a place on the canvas.
 */
export type Ink = (color: string, x: number, y: number) => string;

/** Left, top, right and bottom on the canvas. */
type Edges = [number, number, number, number];

/** A layer being painted: where to go back to, and what to do with it then. */
interface Layer {
  parent: Context2D;
  matrix: Matrix;
  left: number;
  top: number;
  opacity: number;
  /** Device pixels per unit, for the sizes of the effects. */
  scale: number;
  effects: LayerEffect[];
}

/**
 * Paint a display list. The transform `context` has when this is called maps
 * the page (CSS pixels at 100 %) to the canvas; it is the same afterwards.
 * Pictures that are not there yet are left out.
 */
export function paintList(
  context: Context2D,
  list: DisplayList,
  pictures: PictureSource,
  ink?: Ink,
): void {
  if (!isDisplayList(list)) return;
  const { a, b, c, d, e, f } = context.getTransform();
  context.save();
  new Painter(context, [a, b, c, d, e, f], list, pictures, ink).run();
  context.restore();
}

class Painter {
  private readonly words: Uint32Array;
  private readonly floats: Float32Array;
  private readonly fonts: FontEntry[];
  private readonly saved: Matrix[] = [];
  private readonly layers: (Layer | null)[] = [];
  /** From the current coordinates to the canvas. Kept here: asking the canvas is slow. */
  private matrix: Matrix;
  private font = '';
  /** Only for `ink`: what is painted already, and the edges of the current path. */
  private readonly painted: Edges[] = [];
  private outline: Edges | null = null;

  constructor(
    private context: Context2D,
    private readonly base: Matrix,
    private readonly list: DisplayList,
    private readonly pictures: PictureSource,
    private readonly ink?: Ink,
  ) {
    this.words = list.words;
    this.floats = floatsOf(list.words);
    this.fonts = fontsOf(list);
    this.matrix = base;
    this.prepare(context);
  }

  private prepare(context: Context2D) {
    plainText(context);
    context.imageSmoothingQuality = 'high';
  }

  run() {
    const { words } = this;
    for (let at = words[1]; at < words[2]; at += Math.max(1, words[at] >>> 8)) {
      this.command(words[at] & 0xff, at + 1, at + (words[at] >>> 8));
    }
    while (this.layers.length) this.endLayer();
  }

  /** `at` is the first word after the head, `end` the first of the next command. */
  private command(op: number, at: number, end: number) {
    const { context, words, floats } = this;
    switch (op) {
      case Op.Save:
        this.saved.push(this.matrix);
        context.save();
        return;
      case Op.Restore:
        this.matrix = this.saved.pop() ?? this.matrix;
        context.restore();
        this.font = '';
        return;
      case Op.Transform:
        this.setMatrix(multiply(this.matrix, matrixAt(floats, at)));
        return;
      case Op.Path:
        this.path(at, end);
        return;
      case Op.Clip:
        context.clip(RULES[words[at]] ?? 'nonzero');
        return;
      case Op.Fill:
        this.fill(RULES[words[at]] ?? 'nonzero', at + 1);
        if (this.outline) this.painted.push(this.outline);
        return;
      case Op.Stroke:
        this.stroke(at, (style) => {
          context.strokeStyle = this.outline ? this.inked(style, this.outline) : style;
          context.stroke();
        });
        return;
      case Op.FillRect:
        if (this.ink) {
          const [x, y, width, height] = floats.subarray(at, at + 4);
          this.painted.push(this.edges([x, y, x + width, y + height]));
        }
        this.fillRect(floats[at], floats[at + 1], floats[at + 2], floats[at + 3], words[at + 4]);
        return;
      case Op.Line:
        this.line(at, end);
        return;
      case Op.Image:
        this.image(at);
        return;
      case Op.Text:
        this.text(at, false);
        return;
      case Op.StrokeText:
        this.text(at, true);
        return;
      case Op.Layer:
        this.beginLayer(at, end);
        return;
      case Op.EndLayer:
        this.endLayer();
    }
  }

  /** The edges on the canvas of an area in the current coordinates. */
  private edges([left, top, right, bottom]: Edges): Edges {
    const [a, b, c, d, e, f] = this.matrix;
    // A layer is a canvas of its own, which begins elsewhere.
    const [dx, dy] = this.layers.reduce(
      ([x, y], layer) => [x + (layer?.left ?? 0), y + (layer?.top ?? 0)],
      [e, f],
    );
    const xs = [a * left + c * top, a * right + c * top, a * left + c * bottom, a * right + c * bottom];
    const ys = [b * left + d * top, b * right + d * top, b * left + d * bottom, b * right + d * bottom];
    return [Math.min(...xs) + dx, Math.min(...ys) + dy, Math.max(...xs) + dx, Math.max(...ys) + dy];
  }

  /** The colour for text or a line that has these edges on the canvas. */
  private inked<T>(style: T, [left, top, right, bottom]: Edges): T | string {
    if (!this.ink || typeof style !== 'string') return style;
    const [x, y] = [(left + right) / 2, (top + bottom) / 2];
    const isOnFill = this.painted.some(([l, t, r, b]) => x >= l && x <= r && y >= t && y <= b);
    return isOnFill ? style : this.ink(style, x, y);
  }

  private setMatrix(matrix: Matrix) {
    this.matrix = matrix;
    this.context.setTransform(...matrix);
  }

  private scale(): number {
    const [a, b, c, d] = this.matrix;
    return Math.sqrt(Math.abs(a * d - b * c)) || 1;
  }

  /** Level lines stay level on the canvas. */
  private isUpright(): boolean {
    return Math.abs(this.matrix[1]) < 1e-6 && Math.abs(this.matrix[2]) < 1e-6;
  }

  private path(at: number, end: number) {
    const { context, words, floats } = this;
    if (this.ink) this.outline = this.edges(this.reach(at, end));
    context.beginPath();
    while (at < end) {
      const verb = words[at];
      if (verb === 0) context.moveTo(floats[at + 1], floats[at + 2]);
      else if (verb === 1) context.lineTo(floats[at + 1], floats[at + 2]);
      else if (verb === 2) {
        context.quadraticCurveTo(floats[at + 1], floats[at + 2], floats[at + 3], floats[at + 4]);
      } else if (verb === 3) {
        context.bezierCurveTo(
          floats[at + 1],
          floats[at + 2],
          floats[at + 3],
          floats[at + 4],
          floats[at + 5],
          floats[at + 6],
        );
      } else context.closePath();
      at += verb >= 4 ? 1 : verb === 3 ? 7 : verb === 2 ? 5 : 3;
    }
  }

  /** The smallest area with all points of a path. */
  private reach(at: number, end: number): Edges {
    const { words, floats } = this;
    const area: Edges = [Infinity, Infinity, -Infinity, -Infinity];
    while (at < end) {
      const size = words[at] >= 4 ? 1 : words[at] === 3 ? 7 : words[at] === 2 ? 5 : 3;
      for (let i = at + 1; i < at + size; i += 2) {
        area[0] = Math.min(area[0], floats[i]);
        area[1] = Math.min(area[1], floats[i + 1]);
        area[2] = Math.max(area[2], floats[i]);
        area[3] = Math.max(area[3], floats[i + 1]);
      }
      at += size;
    }
    return area;
  }

  private fill(rule: CanvasFillRule, at: number) {
    const { context, words, floats } = this;
    if (words[at] === 3 && !words[at + 8]) {
      // One picture over the whole shape: cut out, which keeps its edges clean.
      const image = this.pictures.get(words[at + 1], readPictureEffects(words, floats, at + 10));
      if (!image) return;
      context.save();
      context.clip(rule);
      context.globalAlpha *= floats[at + 9];
      context.setTransform(...multiply(this.matrix, matrixAt(floats, at + 2)));
      context.drawImage(image.source, 0, 0, 1, 1);
      context.restore();
      return;
    }
    this.withStyle(at, (style) => {
      context.fillStyle = style;
      context.fill(rule);
    });
  }

  /** Calls `apply` with the paint at `at`, with the transform it needs. */
  private withStyle(at: number, apply: (style: string | CanvasGradient | CanvasPattern) => void) {
    const { context, words, floats } = this;
    const kind = words[at];
    if (kind === 0) {
      apply(rgba(words[at + 1]));
    } else if (kind === 1) {
      const gradient = context.createLinearGradient(
        floats[at + 1],
        floats[at + 2],
        floats[at + 3],
        floats[at + 4],
      );
      this.stops(gradient, at + 5);
      apply(gradient);
    } else if (kind === 2) {
      const [x1, y1, r1, x2, y2, r2] = floats.subarray(at + 1, at + 7);
      const gradient = context.createRadialGradient(x1, y1, r1, x2, y2, r2);
      this.stops(gradient, at + 13);
      const { matrix } = this;
      // The path was placed already: only the gradient is transformed.
      this.setMatrix(multiply(matrix, matrixAt(floats, at + 7)));
      apply(gradient);
      this.setMatrix(matrix);
    } else if (kind === 3) {
      const image = this.pictures.get(words[at + 1], readPictureEffects(words, floats, at + 10));
      const pattern =
        image && context.createPattern(image.source, words[at + 8] ? 'repeat' : 'no-repeat');
      if (!image || !pattern) return;
      const [a, b, c, d, e, f] = matrixAt(floats, at + 2);
      setPatternTransform(pattern, [
        a / image.width,
        b / image.width,
        c / image.height,
        d / image.height,
        e,
        f,
      ]);
      const before = context.globalAlpha;
      context.globalAlpha = before * floats[at + 9];
      apply(pattern);
      context.globalAlpha = before;
    } else if (kind === 4) {
      const pattern = context.createPattern(dots(words, at + 1), 'repeat');
      const inverse = invert(this.matrix);
      if (!pattern || !inverse) return;
      setPatternTransform(pattern, multiply(inverse, this.base));
      apply(pattern);
    }
  }

  private stops(gradient: CanvasGradient, at: number) {
    for (let i = 0, stop = at + 1; i < this.words[at]; i++, stop += 2) {
      gradient.addColorStop(this.floats[stop], rgba(this.words[stop + 1]));
    }
  }

  private stroke(at: number, draw: (style: string | CanvasGradient | CanvasPattern) => void) {
    const { context, words, floats } = this;
    const dashes = words[at + 4];
    // Never thinner than a pixel, as in Office.
    context.lineWidth = Math.max(floats[at], 1 / this.scale());
    context.lineCap = CAPS[words[at + 1]] ?? 'butt';
    context.lineJoin = JOINS[words[at + 2]] ?? 'miter';
    context.miterLimit = 8;
    context.setLineDash(dashes ? Array.from(floats.subarray(at + 5, at + 5 + dashes)) : []);
    const erase = words[at + 3] !== 0;
    if (erase) context.globalCompositeOperation = 'destination-out';
    this.withStyle(at + 5 + dashes, draw);
    if (erase) context.globalCompositeOperation = 'source-over';
  }

  /** On whole pixels, so that areas side by side leave no gap. */
  private fillRect(x: number, y: number, width: number, height: number, color: number) {
    const { context, matrix } = this;
    context.fillStyle = rgba(color);
    if (!this.isUpright()) {
      context.fillRect(x, y, width, height);
      return;
    }
    const left = Math.round(matrix[0] * x + matrix[4]);
    const top = Math.round(matrix[3] * y + matrix[5]);
    const right = Math.round(matrix[0] * (x + width) + matrix[4]);
    const bottom = Math.round(matrix[3] * (y + height) + matrix[5]);
    context.setTransform(1, 0, 0, 1, 0, 0);
    context.fillRect(left, top, right - left || 1, bottom - top || 1);
    context.setTransform(...matrix);
  }

  private line(at: number, end: number) {
    const { context, floats, matrix } = this;
    const [x1, y1, x2, y2, width] = floats.subarray(at, at + 5);
    const dashes = Array.from(floats.subarray(at + 6, end));
    const scale = this.scale();
    const color = rgba(this.words[at + 5]);
    context.strokeStyle = this.ink ? this.inked(color, this.edges([x1, y1, x2, y2])) : color;
    context.lineCap = 'butt';
    context.beginPath();
    if (this.isUpright() && (x1 === x2 || y1 === y2)) {
      const thick = Math.max(1, Math.round(width * scale));
      // The middle of an odd number of pixels lies between two.
      const shift = (thick % 2) / 2;
      const place = (value: number) => Math.round(value - shift) + shift;
      const [left, right] = [matrix[0] * x1 + matrix[4], matrix[0] * x2 + matrix[4]];
      const [top, bottom] = [matrix[3] * y1 + matrix[5], matrix[3] * y2 + matrix[5]];
      context.setTransform(1, 0, 0, 1, 0, 0);
      context.lineWidth = thick;
      context.setLineDash(dashes.map((dash) => Math.max(1, Math.round(dash * scale))));
      if (x1 === x2) {
        context.moveTo(place(left), Math.round(top));
        context.lineTo(place(left), Math.round(bottom));
      } else {
        context.moveTo(Math.round(left), place(top));
        context.lineTo(Math.round(right), place(top));
      }
      context.stroke();
      context.setTransform(...matrix);
      return;
    }
    context.lineWidth = Math.max(width, 1 / scale);
    context.setLineDash(dashes);
    context.moveTo(x1, y1);
    context.lineTo(x2, y2);
    context.stroke();
  }

  private image(at: number) {
    const { context, words, floats } = this;
    const image = this.pictures.get(words[at], readPictureEffects(words, floats, at + 10));
    if (!image) return;
    const [left, top, right, bottom, x, y, width, height, opacity] = floats.subarray(
      at + 1,
      at + 10,
    );
    // A part that reaches beyond the picture leaves a margin.
    const [l, t, r, b] = [
      Math.max(0, left),
      Math.max(0, top),
      Math.min(1, right),
      Math.min(1, bottom),
    ];
    if (r <= l || b <= t) return;
    if (this.ink) this.painted.push(this.edges([x, y, x + width, y + height]));
    const toX = (value: number) => x + ((value - left) / (right - left)) * width;
    const toY = (value: number) => y + ((value - top) / (bottom - top)) * height;
    const before = context.globalAlpha;
    context.globalAlpha = before * opacity;
    context.drawImage(
      image.source,
      l * image.width,
      t * image.height,
      (r - l) * image.width,
      (b - t) * image.height,
      toX(l),
      toY(t),
      toX(r) - toX(l),
      toY(b) - toY(t),
    );
    context.globalAlpha = before;
  }

  private text(at: number, outline: boolean) {
    const { context, words, floats } = this;
    const entry = this.fonts[words[at + 2]];
    if (!entry) return;
    const [size, x, baseline, width] = floats.subarray(at + 3, at + 7);
    const text = this.list.text.slice(words[at], words[at] + words[at + 1]);
    const flags = words[at + 7];
    const count = words[at + 8];
    const places = floats.subarray(at + 9, at + 9 + count);
    const font = `${entry.style}${size}px ${entry.families}`;
    if (font !== this.font) {
      context.font = font;
      this.font = font;
    }
    context.direction = flags & 1 ? 'rtl' : 'ltr';

    const write = (piece: string, left: number, top: number) =>
      outline ? context.strokeText(piece, left, top) : context.fillText(piece, left, top);
    const draw = () => {
      if (count) {
        for (let from = 0, to; from < count; from = to) {
          to = from + 1;
          while (to < count && places[to] === places[from]) to++;
          write(text.slice(from, to), x + places[from], baseline);
        }
        return;
      }
      const natural = flags & 2 && width > 0 ? context.measureText(text).width : 0;
      const stretch = natural > 0 ? width / natural : 1;
      if (Math.abs(stretch - 1) < 0.005) {
        write(text, x, baseline);
        return;
      }
      context.setTransform(...multiply(this.matrix, [stretch, 0, 0, 1, x, baseline]));
      write(text, 0, 0);
      context.setTransform(...this.matrix);
    };

    const paint = at + 9 + count;
    const inked = (style: string | CanvasGradient | CanvasPattern) =>
      this.ink ? this.inked(style, this.edges([x, baseline - size * 0.7, x + width, baseline])) : style;
    if (outline) {
      this.stroke(paint, (style) => {
        context.strokeStyle = inked(style);
        draw();
      });
    } else {
      this.withStyle(paint, (style) => {
        context.fillStyle = inked(style);
        draw();
      });
    }
  }

  private beginLayer(at: number, end: number) {
    const { context, floats, matrix } = this;
    const [x, y, width, height, opacity] = floats.subarray(at, at + 5);
    const scale = this.scale();
    const effects = readLayerEffects(this.words, floats, at + 5, end);
    const reach = reachOf(effects) * scale;
    const xs = [x, x + width].flatMap((px) =>
      [y, y + height].map((py) => matrix[0] * px + matrix[2] * py + matrix[4]),
    );
    const ys = [x, x + width].flatMap((px) =>
      [y, y + height].map((py) => matrix[1] * px + matrix[3] * py + matrix[5]),
    );
    // What lies outside the canvas is needed as far as its effects reach back.
    const left = Math.floor(Math.max(Math.min(...xs), -reach)) - 2;
    const top = Math.floor(Math.max(Math.min(...ys), -reach)) - 2;
    const right = Math.ceil(Math.min(Math.max(...xs), context.canvas.width + reach)) + 2;
    const bottom = Math.ceil(Math.min(Math.max(...ys), context.canvas.height + reach)) + 2;
    const surface = right > left && bottom > top ? makeCanvas(right - left, bottom - top) : null;
    if (!surface) {
      // Out of sight, or no memory left: paint without the effects.
      this.layers.push(null);
      this.saved.push(matrix);
      context.save();
      context.globalAlpha *= opacity;
      return;
    }
    this.layers.push({ parent: context, matrix, left, top, opacity, scale, effects });
    this.context = surface;
    this.prepare(surface);
    this.font = '';
    this.setMatrix([matrix[0], matrix[1], matrix[2], matrix[3], matrix[4] - left, matrix[5] - top]);
  }

  private endLayer() {
    const layer = this.layers.pop();
    this.font = '';
    if (layer === undefined) return;
    if (layer === null) {
      this.matrix = this.saved.pop() ?? this.matrix;
      this.context.restore();
      return;
    }
    const { parent, matrix, left, top, opacity, scale, effects } = layer;
    composeLayer(parent, this.context, left, top, opacity, scale, effects);
    this.context = parent;
    this.setMatrix(matrix);
  }
}

function invert([a, b, c, d, e, f]: Matrix): Matrix | null {
  const det = a * d - b * c;
  if (!Number.isFinite(1 / det)) return null;
  return [d / det, -b / det, -c / det, a / det, (c * f - d * e) / det, (b * e - a * f) / det];
}

function setPatternTransform(pattern: CanvasPattern, [a, b, c, d, e, f]: Matrix) {
  pattern.setTransform({ a, b, c, d, e, f });
}

/** The eight by eight dots of a pattern: two colours and two words of bits. */
function dots(words: Uint32Array, at: number): CanvasImageSource {
  const context = makeCanvas(8, 8)!;
  for (let row = 0; row < 8; row++) {
    const bits = words[at + (row < 4 ? 2 : 3)] >>> (24 - 8 * (row % 4));
    for (let column = 0; column < 8; column++) {
      context.fillStyle = rgba(words[at + ((bits >> (7 - column)) & 1 ? 0 : 1)]);
      context.fillRect(column, row, 1, 1);
    }
  }
  return context.canvas;
}
