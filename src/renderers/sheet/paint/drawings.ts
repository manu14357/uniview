import { paintList, type DisplayList, type Ink, type PictureSource } from '../../office/painter';
import type { Axes } from '../axis';
import type { SheetDrawing } from '../protocol';
import type { Box } from './fills';

/** The drawings of a sheet: where they are, and how to paint those that are there. */
export interface DrawingSource {
  list: SheetDrawing[];
  /** Width and height of each in pixels at 100 %. */
  sizes: [number, number][];
  /** How to paint the one with this number; asks for it when it is missing. */
  get(number: number): DisplayList | null;
  pictures: PictureSource;
}

/** Place of a drawing on the sheet, in screen pixels from its first cell. */
export function drawingBox({ anchor }: SheetDrawing, { rows, cols }: Axes, scale: number): Box {
  const corner = ([col, x, xPart, row, y, yPart]: NonNullable<SheetDrawing['anchor']['from']>) => {
    const [width, height] = [cols.size(Math.min(col, cols.count - 1)), rows.size(Math.min(row, rows.count - 1))];
    return [
      cols.start(Math.min(col, cols.count)) + Math.min(x * scale + xPart * width, width),
      rows.start(Math.min(row, rows.count)) + Math.min(y * scale + yPart * height, height),
    ];
  };
  const [left, top] = anchor.from ? corner(anchor.from) : (anchor.at ?? [0, 0]).map((n) => n * scale);
  if (anchor.to) {
    const [right, bottom] = corner(anchor.to);
    return [left, top, Math.max(0, right - left), Math.max(0, bottom - top)];
  }
  const [width, height] = anchor.size ?? [0, 0];
  return [left, top, width * scale, height * scale];
}

/** Everything that a drawing lies on is hidden, and the drawing with it. A level line is not: it has no height of its own. */
export function isCollapsed({ anchor: { from, to } }: SheetDrawing, { rows, cols }: Axes, [, , width, height]: Box): boolean {
  if (!from || !to) return width < 1 && height < 1;
  const none = width < 1 && to[0] > from[0] && !cols.size(Math.min(from[0], cols.count - 1));
  return none || (height < 1 && (width < 1 || (to[3] > from[3] && !rows.size(Math.min(from[3], rows.count - 1)))));
}

/** Paint the drawings that can be seen; the canvas is clipped to the pane. `ink`: for what has no background of its own. */
export function paintDrawings(
  context: CanvasRenderingContext2D,
  source: DrawingSource,
  axes: Axes,
  scale: number,
  dx: number,
  dy: number,
  mirrored: (box: Box) => Box,
  ink?: Ink,
): void {
  const { width: viewWidth, height: viewHeight } = context.canvas;
  source.list.forEach((drawing, number) => {
    const place = drawingBox(drawing, axes, scale);
    if (isCollapsed(drawing, axes, place)) return;
    const [x, y, width, height] = mirrored([place[0] + dx, place[1] + dy, place[2], place[3]]);
    // Shadows, arrows and shapes that are turned reach out of their place.
    const more = Math.max(width, height) / 2 + 20 * scale;
    if (x - more > viewWidth || y - more > viewHeight || x + width + more < 0 || y + height + more < 0) return;
    const list = source.get(number);
    if (!list) return;
    const [fullWidth, fullHeight] = source.sizes[number];
    context.save();
    const along = (size: number, full: number) => (full >= 1 && size >= 1 ? size / full : scale);
    context.setTransform(along(width, fullWidth), 0, 0, along(height, fullHeight), x, y);
    paintList(context, list, source.pictures, ink);
    context.restore();
  });
}
