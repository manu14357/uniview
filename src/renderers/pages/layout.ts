import type { Box, PageSize, ViewSize } from './types';

/** Space between two pages, and around them. */
export const GAP = 16;
export const PADDING = 24;
export const MAX_ZOOM = 8;

/**
 * Pages up to this many device pixels are drawn whole. Larger ones (a high
 * zoom, a poster) are drawn whole at a lower resolution, with the visible part
 * in full resolution on top. It stays under what iOS Safari allows a canvas.
 */
export const MAX_WHOLE_PIXELS = 9_000_000;
/** Longest side of a canvas that every browser draws; the pages of a roll are very long. */
export const MAX_SIDE = 16_384;
/** Size of the whole page behind the sharp visible part. */
const BACKDROP_PIXELS = 3_000_000;
/** Largest canvas for the visible part. */
const MAX_PART_PIXELS = 16_000_000;

/** Device pixels per CSS pixel for drawing the whole page, and whether the visible part needs its own canvas. */
export function drawScale(page: PageSize, zoom: number, dpr: number): { scale: number; partial: boolean } {
  const area = Math.max(1, page.width * page.height);
  const scale = zoom * dpr;
  const longest = Math.max(1, page.width, page.height);
  if (area * scale * scale <= MAX_WHOLE_PIXELS && longest * scale <= MAX_SIDE) return { scale, partial: false };
  return { scale: Math.min(scale, Math.sqrt(BACKDROP_PIXELS / area), MAX_SIDE / longest), partial: true };
}

/** The canvas for the whole page: exactly the pixels it covers on screen, or the picture is blurred. */
export function wholeCanvas(page: PageSize, zoom: number, dpr: number) {
  const { scale, partial } = drawScale(page, zoom, dpr);
  const side = (length: number) => (partial ? pixels(length, scale) : Math.max(1, Math.floor(length * zoom * dpr)));
  return { width: side(page.width), height: side(page.height), scale };
}

/** The zooms at which the first page is as wide as the view, and at which all of it can be seen. */
export function fitZooms(first: PageSize | undefined, view: { width: number; height: number }) {
  // In a view smaller than its margins, a page still has a size.
  const width = first ? Math.max(1, view.width - PADDING * 2) / Math.max(1, first.width) : 1;
  const page = first ? Math.min(width, Math.max(1, view.height - PADDING * 2) / Math.max(1, first.height)) : 1;
  return { width, page, auto: first && first.width > first.height ? page : Math.min(width, 1.5) };
}

/**
 * What the view will ask for first, so that an engine can draw it while the
 * page still sets up the view. Null when only the page can tell.
 */
export function firstPicture(pages: readonly PageSize[], index: number, view: ViewSize) {
  if (!pages[index] || !view.width || !view.height) return null;
  const zoom = fitZooms(pages[0], view).auto;
  if (zoom > Math.min(MAX_ZOOM, zoomThatFits(pages, TALLEST_ANYWHERE))) return null;
  return wholeCanvas(pages[index], zoom, view.dpr);
}

/** Firefox makes no element taller than this, other browsers almost twice as tall. */
const TALLEST_ANYWHERE = 17_800_000;
let tallest: number | undefined;

/** The height up to which pages can be put below each other in this browser. */
export function tallestContent(): number {
  if (tallest === undefined) {
    const probe = document.createElement('div');
    probe.style.cssText = 'position:absolute;visibility:hidden;width:1px;height:100000000px';
    const holder = document.createElement('div');
    holder.style.cssText = 'position:absolute;overflow:hidden;width:1px;height:1px';
    holder.append(probe);
    document.body.append(holder);
    // A little less, for the rounding of the browser.
    tallest = Math.max(TALLEST_ANYWHERE, probe.getBoundingClientRect().height * 0.99);
    holder.remove();
  }
  return tallest;
}

/** The zoom at which all the pages below each other are this tall; the gaps stay as they are. */
function zoomThatFits(pages: readonly PageSize[], limit: number): number {
  const height = pages.reduce((sum, page) => sum + page.height, 0);
  return (limit - GAP * (pages.length + 3)) / Math.max(1, height);
}

/** The zoom up to `most` at which all the pages still find room below each other. */
export function largestZoom(pages: readonly PageSize[], most: number): number {
  return zoomThatFits(pages, TALLEST_ANYWHERE) >= most ? most : Math.min(most, zoomThatFits(pages, tallestContent()));
}

/** Device pixels per CSS pixel; more than three cannot be seen. Only on a page. */
export const pixelRatio = () => Math.min(window.devicePixelRatio || 1, 3);

/** The canvas size for a length at a scale: at least one pixel, whatever the document says. */
export const pixels = (length: number, scale: number) => Math.max(1, Math.round(length * scale));

/**
 * The part of a page to draw for a visible part: somewhat larger, so that a
 * little scrolling needs no new drawing. In device pixels of the scaled page.
 */
export function partToDraw(page: PageSize, visible: Box, scale: number): Box {
  const width = pixels(page.width, scale);
  const height = pixels(page.height, scale);
  let marginX = visible.width * 0.25;
  let marginY = visible.height * 0.25;
  const area = (visible.width + 2 * marginX) * (visible.height + 2 * marginY) * scale * scale;
  if (area > MAX_PART_PIXELS) marginX = marginY = 0;
  const clamp = (value: number, limit: number) => Math.min(limit, Math.max(0, value));
  const x = clamp(Math.floor((visible.x - marginX) * scale), width - 1);
  const y = clamp(Math.floor((visible.y - marginY) * scale), height - 1);
  const right = clamp(Math.ceil((visible.x + visible.width + marginX) * scale), width);
  const bottom = clamp(Math.ceil((visible.y + visible.height + marginY) * scale), height);
  return { x, y, width: Math.max(1, right - x), height: Math.max(1, bottom - y) };
}

/** Whether `outer` covers `inner`, give or take a rounding error. */
export function covers(outer: Box, inner: Box, slack = 0): boolean {
  return (
    outer.x <= inner.x + slack &&
    outer.y <= inner.y + slack &&
    outer.x + outer.width >= inner.x + inner.width - slack &&
    outer.y + outer.height >= inner.y + inner.height - slack
  );
}

/** Size of a page after the viewer turned it. */
export function rotatedSize<T extends { width: number; height: number }>(base: T, rotation: number): T {
  return rotation % 180 === 0 ? base : { ...base, width: base.height, height: base.width };
}

/** Where a part of the turned page lies on the page itself, `page` being the size before turning. */
export function unrotated(part: Box, page: { width: number; height: number }, rotation: number): Box {
  const { x, y, width, height } = part;
  switch (rotation % 360) {
    case 90:
      return { x: y, y: page.height - x - width, width: height, height: width };
    case 180:
      return { x: page.width - x - width, y: page.height - y - height, width, height };
    case 270:
      return { x: page.width - y - height, y: x, width: height, height: width };
    default:
      return part;
  }
}

/** CSS transform that turns a page of this size around, back into its top left corner. */
export function turn(width: number, height: number, rotation: number): string | undefined {
  switch (rotation % 360) {
    case 90:
      return `translate(${height}px, 0) rotate(90deg)`;
    case 180:
      return `translate(${width}px, ${height}px) rotate(180deg)`;
    case 270:
      return `translate(0, ${width}px) rotate(270deg)`;
    default:
      return undefined;
  }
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
