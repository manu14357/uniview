type PdfJs = typeof import('pdfjs-dist');

let loading: Promise<PdfJs> | null = null;

/** Load pdf.js once, with its worker shared by every viewer on the page. */
export function loadPdfJs(): Promise<PdfJs> {
  loading ??= import('pdfjs-dist').then((pdfjs) => {
    const options = pdfjs.GlobalWorkerOptions;
    if (!options.workerPort && !options.workerSrc) {
      options.workerPort = new Worker(new URL('./pdf.worker.ts', import.meta.url), { type: 'module' });
    }
    return pdfjs;
  });
  loading.catch(() => {
    loading = null;
  });
  return loading;
}

/** Largest canvas most browsers (iOS Safari in particular) will allocate. */
export const MAX_CANVAS_PIXELS = 16_000_000;

/** Device pixel ratio for a canvas of the given CSS size, reduced to stay under the canvas limit. */
export function outputScale(cssWidth: number, cssHeight: number, dpr: number): number {
  const area = cssWidth * cssHeight;
  if (area <= 0) return dpr;
  return Math.max(0.25, Math.min(dpr, Math.sqrt(MAX_CANVAS_PIXELS / area)));
}

export interface PageSize {
  width: number;
  height: number;
}

/** Size of a page at scale 1 after its own rotation plus the viewer rotation. */
export function rotatedSize(base: PageSize, rotation: number): PageSize {
  return rotation % 180 === 0 ? base : { width: base.height, height: base.width };
}

/** Top offset of every page plus the total height, for pages stacked with a gap. */
export function pageOffsets(heights: number[], gap: number, padding: number): { tops: number[]; total: number } {
  const tops = new Array<number>(heights.length);
  let y = padding;
  for (let i = 0; i < heights.length; i++) {
    tops[i] = y;
    y += heights[i] + gap;
  }
  return { tops, total: heights.length ? y - gap + padding : padding * 2 };
}

/** Index of the last page whose top is at or above `y` (binary search). */
export function pageAt(tops: number[], y: number): number {
  let lo = 0;
  let hi = tops.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (tops[mid] <= y) lo = mid;
    else hi = mid - 1;
  }
  return Math.max(0, lo);
}
