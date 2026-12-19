export type Context2D = CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D;

/** Browsers refuse canvases much larger than this, and memory runs out before. */
const MOST_PIXELS = 64 << 20;

/** An empty canvas that is not on the page, or null if there is none to be had. */
export function makeCanvas(
  width: number,
  height: number,
  settings?: CanvasRenderingContext2DSettings,
): Context2D | null {
  if (!(width >= 1 && height >= 1) || width * height > MOST_PIXELS) return null;
  try {
    if (typeof OffscreenCanvas !== 'undefined') {
      return new OffscreenCanvas(width, height).getContext('2d', settings) as Context2D | null;
    }
    const canvas = document.createElement('canvas');
    canvas.width = width;
    canvas.height = height;
    return canvas.getContext('2d', settings);
  } catch {
    return null;
  }
}
