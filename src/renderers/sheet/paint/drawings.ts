import type { Axes } from '../axis';
import type { SheetDrawing } from '../protocol';
import type { Box } from './fills';

/** The pictures of a sheet, and their files as far as they are there. */
export interface DrawingSource {
  list: SheetDrawing[];
  /** The picture with this number; asks for it when it is missing. */
  image(number: number): CanvasImageSource | null;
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

/** Paint the drawings that can be seen; the canvas is clipped to the pane. */
export function paintDrawings(
  context: CanvasRenderingContext2D,
  source: DrawingSource,
  axes: Axes,
  scale: number,
  dx: number,
  dy: number,
  mirrored: (box: Box) => Box,
): void {
  const { width: viewWidth, height: viewHeight } = context.canvas;
  for (const drawing of source.list) {
    if (drawing.image === undefined) continue;
    const place = drawingBox(drawing, axes, scale);
    const [x, y, width, height] = mirrored([place[0] + dx, place[1] + dy, place[2], place[3]]);
    if (width < 1 || height < 1 || x > viewWidth || y > viewHeight || x + width < 0 || y + height < 0) continue;
    const image = source.image(drawing.image);
    if (!image) continue;
    const full = imageSize(image);
    const [left, top, right, bottom] = drawing.crop ?? [0, 0, 0, 0];
    context.save();
    context.globalAlpha = drawing.opacity ?? 1;
    context.translate(x + width / 2, y + height / 2);
    if (drawing.rotation) context.rotate((drawing.rotation * Math.PI) / 180);
    if (drawing.flip) context.scale(drawing.flip[0] ? -1 : 1, drawing.flip[1] ? -1 : 1);
    // On its side, the file gives the size the picture has after turning.
    const isTurned = !!drawing.rotation && Math.abs((((drawing.rotation % 180) + 180) % 180) - 90) < 45 && !!anchorIsTurned(drawing);
    const [w, h] = isTurned ? [height, width] : [width, height];
    context.imageSmoothingQuality = 'high';
    context.drawImage(
      image,
      Math.max(0, left) * full.width,
      Math.max(0, top) * full.height,
      Math.max(1, full.width * (1 - Math.max(0, left) - Math.max(0, right))),
      Math.max(1, full.height * (1 - Math.max(0, top) - Math.max(0, bottom))),
      -w / 2,
      -h / 2,
      w,
      h,
    );
    context.restore();
  }
}

/** Two cells as corners enclose the turned picture; a size is that before turning. */
function anchorIsTurned({ anchor }: SheetDrawing): boolean {
  return !!anchor.to;
}

function imageSize(image: CanvasImageSource): { width: number; height: number } {
  const { width, height } = image as ImageBitmap;
  return { width, height };
}
