import type { CadLabel } from './protocol';

/**
 * Drawing text the engine for DWG files hands over as labels (see protocol `CadLabel`):
 * Japanese, Chinese, Korean and full-width Latin, which AutoCAD draws with a
 * bigfont. MS Gothic first: it is what Japanese bigfonts look like, and its
 * cells match the engine's layout (half-width Latin, full-width the rest).
 */
export const LABEL_FONT_FAMILY =
  '"MS Gothic", "Yu Gothic", Meiryo, "Hiragino Sans", "Noto Sans JP", "Noto Sans CJK JP", "Source Han Sans JP", "Microsoft YaHei", "Malgun Gothic", sans-serif';

/** Font size the text is measured and drawn at, before scaling. */
const FONT_PX = 100;
/** Ends a list of fonts that starts with the one a drawing names, by what that is like. */
const SIMILAR: [RegExp, string][] = [
  [/century gothic|futura|avant/i, '"Century Gothic", "URW Gothic", Questrial, Futura, Arial, sans-serif'],
  [/times|roman|serif|garamond|georgia|cambria|book/i, '"Times New Roman", Tinos, "Liberation Serif", serif'],
  [/courier|mono|consol/i, '"Courier New", Cousine, "Liberation Mono", monospace'],
  [/script|scrp/i, '"Segoe Script", "Brush Script MT", cursive'],
  [/./, `Arial, Arimo, "Liberation Sans", ${LABEL_FONT_FAMILY}`],
];

/** The CSS fonts to write a label with. */
export function labelFamily(label: CadLabel): string {
  if (!label.f) return LABEL_FONT_FAMILY;
  const name = label.f.replace(/["\\\n\r\f]/g, '');
  return `"${name}", ${SIMILAR.find(([like]) => like.test(name))?.[1] ?? 'sans-serif'}`;
}

/** The CSS font of a label at a size in pixels. */
export function labelFont(label: CadLabel, size: number): string {
  return `${label.b ? 'bold ' : ''}${size}px ${labelFamily(label)}`;
}
/** Ideographs fill about this much of the em; the text height is their height. */
const INK = 0.88;

const widths = new WeakMap<CadLabel, number>();
let measureContext: CanvasRenderingContext2D | null | undefined;

/** Width by the engine's cells: half an em for Latin and half-width kana, an em for the rest. */
function cellWidth(text: string): number {
  let width = 0;
  for (const ch of text) {
    const code = ch.codePointAt(0)!;
    const half = code < 0x2000 || (code >= 0xff61 && code <= 0xff9f);
    width += half ? FONT_PX / 2 : FONT_PX;
  }
  return width;
}

/** Advance width of a label's text at {@link FONT_PX}. */
function measure(label: CadLabel): number {
  let width = widths.get(label);
  if (width === undefined) {
    if (measureContext === undefined) {
      measureContext =
        typeof document === 'undefined' ? null : document.createElement('canvas').getContext('2d');
    }
    if (measureContext) {
      const font = labelFont(label, FONT_PX);
      if (measureContext.font !== font) measureContext.font = font;
      width = measureContext.measureText(label.t).width;
    } else {
      width = cellWidth(label.t);
    }
    widths.set(label, width);
  }
  return width;
}

/**
 * Affine map from text space (font pixels at {@link FONT_PX}, y down, origin
 * on the baseline at the start) to scene coordinates (relative to the scene
 * origin, y up): `[a, b, c, d, e, f]` with x' = a·x + c·y + e, y' = b·x + d·y + f.
 */
export function labelMatrix(label: CadLabel): [number, number, number, number, number, number] {
  const width = Math.max(measure(label), 1e-6);
  let kx = ((label.em ?? label.h) * label.w) / FONT_PX;
  let ky = label.em ? label.em / FONT_PX : label.h / (INK * FONT_PX);
  let anchorX = label.x;
  let anchorY = label.y;
  let shiftX = 0;
  let shiftY = 0;
  const fitted = label.fl !== undefined && label.fx !== undefined && label.fy !== undefined;
  if (fitted && (label.ha === 3 || label.ha === 5)) {
    // Stretch between the two points: fit keeps the height, aligned scales it.
    anchorX = label.fx!;
    anchorY = label.fy!;
    kx = label.fl! / width;
    if (label.ha === 3) ky = kx / (INK * Math.max(label.w, 1e-6));
  } else {
    const advance = width * kx;
    if (label.ha === 1 || label.ha === 4) shiftX = -advance / 2;
    else if (label.ha === 2) shiftX = -advance;
    if (label.va === 2 || label.ha === 4) shiftY = -label.h / 2;
    else if (label.va === 3) shiftY = -label.h;
  }
  if (label.bk) shiftX = -shiftX;
  const oblique = Math.tan(label.ob || 0);
  const local = (tx: number, ty: number): [number, number] => {
    let x = tx * kx + shiftX;
    let y = -ty * ky + shiftY;
    if (label.bk) x = -x;
    if (label.ud) y = -y;
    x += y * oblique;
    return [
      anchorX + label.ax[0] * x + label.ay[0] * y,
      anchorY + label.ax[1] * x + label.ay[1] * y,
    ];
  };
  const [ox, oy] = local(0, 0);
  const [xx, xy] = local(1, 0);
  const [yx, yy] = local(0, 1);
  return [xx - ox, xy - oy, yx - ox, yy - oy, ox, oy];
}

/** Corners of the box a label fills, in scene coordinates. */
export function labelCorners(label: CadLabel): [number, number][] {
  const [a, b, c, d, e, f] = labelMatrix(label);
  const width = measure(label);
  const [top, bottom] = [-INK * FONT_PX, (1 - INK) * FONT_PX];
  return [[0, top], [width, top], [width, bottom], [0, bottom]].map(([x, y]) => [a * x + c * y + e, b * x + d * y + f]);
}

const luminance = (c: readonly number[]) => (0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]) / 255;

/**
 * Colour of a label on a surface, 0-255: ACI 7 takes the ink colour, and
 * colours too close to the surface are pulled towards the ink, as the shaders do.
 */
export function labelRgb(
  label: CadLabel,
  ink: readonly number[],
  surface: readonly number[],
): [number, number, number] {
  let rgb: number[] = label.a7 ? [...ink] : [...label.c];
  if (!label.a7 && Math.abs(luminance(rgb) - luminance(surface)) < 0.18) {
    rgb = rgb.map((v, i) => v + (ink[i] - v) * 0.65);
  }
  const [r, g, b] = rgb.map((v) => Math.round(Math.min(255, Math.max(0, v))));
  return [r, g, b];
}

export interface LabelView {
  /** Scene coordinates at the centre of the canvas. */
  centerX: number;
  centerY: number;
  /** Device pixels per scene unit. */
  scale: number;
  /** Canvas size in device pixels. */
  width: number;
  height: number;
}

/**
 * Draw labels onto a 2D canvas. `visible` filters by layer index; colours are
 * 0-255 RGB. Text smaller than about a pixel is skipped.
 */
export function drawLabels(
  ctx: CanvasRenderingContext2D,
  labels: readonly CadLabel[],
  view: LabelView,
  visible: (layer: number) => boolean,
  ink: readonly number[],
  surface: readonly number[],
): void {
  if (!labels.length) return;
  const { centerX, centerY, scale, width, height } = view;
  ctx.save();
  ctx.textBaseline = 'alphabetic';
  ctx.textAlign = 'left';
  let current = '';
  for (const label of labels) {
    if (!visible(label.l)) continue;
    const pixels = label.h * scale;
    if (pixels < 0.8) continue;
    const [a, b, c, d, e, f] = labelMatrix(label);
    const sx = (e - centerX) * scale + width / 2;
    const sy = height / 2 - (f - centerY) * scale;
    // Rough reach of the text from its start, for culling.
    const reach = (Math.hypot(a, b) * measure(label) + label.h * 2) * scale;
    if (sx < -reach || sy < -reach || sx > width + reach || sy > height + reach) continue;
    const font = labelFont(label, FONT_PX);
    if (font !== current) ctx.font = current = font;
    ctx.setTransform(a * scale, -b * scale, c * scale, -d * scale, sx, sy);
    ctx.fillStyle = `rgba(${labelRgb(label, ink, surface).join(',')},${label.op ?? 1})`;
    ctx.fillText(label.t, 0, 0);
  }
  ctx.restore();
}

/**
 * Labels alone on a transparent canvas covering `rect` (scene coordinates),
 * in colours for a white page; for PDF pages, whose fonts lack CJK glyphs.
 * Null when no visible label is big enough to show.
 */
export function labelsImage(
  labels: readonly CadLabel[],
  visible: (layer: number) => boolean,
  rect: readonly [number, number, number, number],
  width: number,
  height: number,
): HTMLCanvasElement | null {
  if (!labels.some((label) => visible(label.l))) return null;
  const [minX, minY, maxX, maxY] = rect;
  const canvas = document.createElement('canvas');
  canvas.width = Math.max(1, Math.round(width));
  canvas.height = Math.max(1, Math.round(height));
  const ctx = canvas.getContext('2d');
  if (!ctx) return null;
  const view: LabelView = {
    centerX: (minX + maxX) / 2,
    centerY: (minY + maxY) / 2,
    scale: canvas.width / Math.max(maxX - minX, 1e-6),
    width: canvas.width,
    height: canvas.height,
  };
  drawLabels(ctx, labels, view, visible, [0, 0, 0], [255, 255, 255]);
  return canvas;
}

const hex = ([r, g, b]: readonly number[]) =>
  `#${((1 << 24) | (r << 16) | (g << 8) | b).toString(16).slice(1)}`;

const escapeXml = (text: string) =>
  text.replace(/[<>&"]/g, (ch) => ({ '<': '&lt;', '>': '&gt;', '&': '&amp;', '"': '&quot;' })[ch]!);

/**
 * SVG `<text>` elements for labels, in scene coordinates with y up (to go
 * inside a `scale(1,-1)` group). Colours are for a white page.
 */
export function labelsToSvg(
  labels: readonly CadLabel[],
  visible: (layer: number) => boolean,
): string {
  const fmt = (v: number) => (Math.abs(v) < 1e-12 ? '0' : Number(v.toPrecision(9)).toString());
  const parts: string[] = [];
  for (const label of labels) {
    if (!visible(label.l)) continue;
    const [a, b, c, d, e, f] = labelMatrix(label);
    const look = `${label.f ? ` font-family="${escapeXml(labelFamily(label))}"` : ''}${label.b ? ' font-weight="bold"' : ''}`;
    parts.push(
      `<text transform="matrix(${[a, b, c, d, e, f].map(fmt).join(' ')})"${look} fill="${hex(labelRgb(label, [0, 0, 0], [255, 255, 255]))}"${label.op < 1 ? ` fill-opacity="${fmt(label.op)}"` : ''}>${escapeXml(label.t)}</text>`,
    );
  }
  if (!parts.length) return '';
  // Text space has y down; the matrix maps it into the y-up group.
  return `<g font-family='${LABEL_FONT_FAMILY.replace(/'/g, '')}' font-size="${FONT_PX}" stroke="none">\n${parts.join('\n')}\n</g>`;
}
