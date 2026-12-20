import { AsciiWriter } from './asciiWriter';
import { utf16Hex, type PdfFile } from './pdfFile';
import type { PdfFonts } from './pdfFonts';
import type { CadLabel } from '../protocol';

/**
 * Units per point. Coordinates are written as whole numbers of these, which is
 * shorter and quicker to read than decimals. One is 0.0035 mm, finer than any
 * printer.
 */
export const UNITS = 100;

/** Paths joined into one before they are drawn: readers slow down on very long ones. */
const MAX_PATH_POINTS = 4000;

type Matrix = readonly [number, number, number, number, number, number];

/** A number that is not a coordinate: a matrix entry, a colour, an opacity. */
function real(value: number): string {
  if (!Number.isFinite(value)) return '0';
  // PDF has no exponents.
  return value.toFixed(5).replace(/\.?0+$/, '').replace(/^-0$/, '0');
}

function rgb(color: string): string {
  const value = parseInt(color.slice(1), 16);
  return [value >> 16, (value >> 8) & 255, value & 255].map((v) => real(v / 255)).join(' ');
}

/**
 * One page: lines, filled triangles, text and pictures. Widths and the places
 * of text and pictures are in {@link UNITS} from the bottom left corner, y up;
 * points of shapes are in the units of the drawing, see {@link place}. Shapes
 * that look the same and follow each other go into one path.
 */
export class PdfPage {
  private readonly out = new AsciiWriter();
  private scale = 1;
  private left = 0;
  private bottom = 0;
  private readonly alphas = new Set<number>();
  private readonly images: number[] = [];
  /** Last value written of each setting, to write only changes. */
  private readonly state = new Map<string, string>();
  private pathPoints = 0;
  private paint = '';

  /** Width and height in points. */
  constructor(
    private readonly width: number,
    private readonly height: number,
  ) {
    this.write(`${real(1 / UNITS)} 0 0 ${real(1 / UNITS)} 0 0 cm 1 J 1 j`);
  }

  /** Points of shapes from here on: times `scale`, then moved by `left` and `bottom`. */
  place(scale: number, left: number, bottom: number): void {
    this.scale = scale;
    this.left = left;
    this.bottom = bottom;
  }

  private write(operators: string): void {
    this.out.text(operators);
    this.out.text('\n');
  }

  private point(x: number, y: number, operator: string): void {
    this.out.number(x);
    this.out.number(y);
    this.out.text(operator);
  }

  private set(name: string, operators: string): void {
    if (this.state.get(name) === operators) return;
    this.closePath();
    this.state.set(name, operators);
    this.write(operators);
  }

  private setAlpha(alpha: number): void {
    if (alpha < 255) this.alphas.add(alpha);
    if (alpha < 255 || this.state.has('alpha')) {
      if (alpha === 255) this.alphas.add(255);
      this.set('alpha', `/A${alpha} gs`);
    }
  }

  private startPath(paint: string, points: number): void {
    if (this.paint !== paint || this.pathPoints + points > MAX_PATH_POINTS) this.closePath();
    this.paint = paint;
    this.pathPoints += points;
  }

  private closePath(): void {
    if (this.paint) this.write(this.paint);
    this.paint = '';
    this.pathPoints = 0;
  }

  /** Draw nothing outside a rectangle from here on. */
  clip(x: number, y: number, width: number, height: number): void {
    this.closePath();
    this.write(`${[x, y, width, height].map(Math.round).join(' ')} re W n`);
  }

  strokeStyle(color: string, alpha: number, width: number, dash: { array: number[]; offset: number } | null): void {
    this.set('stroke', `${rgb(color)} RG`);
    this.setAlpha(alpha);
    this.set('width', `${Math.round(width)} w`);
    this.set('dash', dash ? `[${dash.array.map(Math.round).join(' ')}] ${Math.round(dash.offset)} d` : '[] 0 d');
  }

  fillStyle(color: string, alpha: number): void {
    this.set('fill', `${rgb(color)} rg`);
    this.setAlpha(alpha);
  }

  /** A line through `points` (x, y, x, y…). One without length becomes a dot. */
  line(points: readonly number[]): void {
    this.startPath('S', points.length / 2);
    const { scale, left, bottom } = this;
    let x = Math.round(points[0] * scale + left);
    let y = Math.round(points[1] * scale + bottom);
    this.point(x, y, 'm\n');
    let moved = false;
    for (let i = 2; i + 1 < points.length; i += 2) {
      const nextX = Math.round(points[i] * scale + left);
      const nextY = Math.round(points[i + 1] * scale + bottom);
      if (nextX === x && nextY === y) continue;
      x = nextX;
      y = nextY;
      moved = true;
      this.point(x, y, 'l\n');
    }
    if (!moved) this.point(x, y, 'l\n');
  }

  /**
   * A filled triangle. All are written turning the same way, so that the edge
   * two of them share inside one path leaves no light seam.
   */
  triangle(points: readonly number[]): void {
    const { scale, left, bottom } = this;
    const [ax, ay, bx, by, cx, cy] = points.map((v, i) => Math.round(v * scale + (i % 2 ? bottom : left)));
    const other = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax) < 0;
    this.startPath('f', 3);
    this.point(ax, ay, 'm\n');
    this.point(other ? cx : bx, other ? cy : by, 'l\n');
    this.point(other ? bx : cx, other ? by : cy, 'l h\n');
  }

  /** A picture object of the file, stretched over a rectangle. */
  image(id: number, x: number, y: number, width: number, height: number): void {
    this.closePath();
    this.images.push(id);
    this.write(`q ${[width, 0, 0, height, x, y].map(Math.round).join(' ')} cm /I${id} Do Q`);
  }

  /** Text in the fill colour; `matrix` maps its space, one unit to the font size, to the page. */
  label(label: CadLabel, matrix: Matrix, fonts: PdfFonts): void {
    const runs = fonts.encode(label);
    if (!runs.length) return;
    this.closePath();
    const shown = runs.map((run) => `/F${run.font} 1 Tf <${run.codes}> Tj`).join(' ');
    // The words themselves, for readers that search, copy or read aloud.
    this.write(
      `/Span << /ActualText <FEFF${utf16Hex(label.t)}> >> BDC BT ${matrix.map(real).join(' ')} Tm ${shown} ET EMC`,
    );
  }

  /** Add the page to a file. The result is its `/Page` object. */
  async finish(file: PdfFile, pages: number, fonts: PdfFonts): Promise<number> {
    this.closePath();
    const content = await file.addStream('', this.out.blob());
    const alphas = [...this.alphas].map((alpha) => {
      const value = real(alpha / 255);
      return `/A${alpha} << /CA ${value} /ca ${value} >>`;
    });
    const images = this.images.map((id) => `/I${id} ${id} 0 R`);
    const resources = [
      `/ExtGState << ${alphas.join(' ')} >>`,
      `/XObject << ${images.join(' ')} >>`,
      `/Font << ${(await fonts.finish(file)).join(' ')} >>`,
    ];
    return file.add(
      `<< /Type /Page /Parent ${pages} 0 R /MediaBox [0 0 ${real(this.width)} ${real(this.height)}]` +
        ` /Contents ${content} 0 R /Resources << ${resources.join(' ')} >> >>`,
    );
  }
}
