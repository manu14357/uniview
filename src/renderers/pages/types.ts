/**
 * The contract between {@link PagedView} and a viewer of paged documents (PDF,
 * Word, PowerPoint). All lengths are CSS pixels of the page at 100 %, measured
 * from its top left corner; 100 % shows a page at its printed size (96 px per
 * inch).
 */

export interface PageSize {
  width: number;
  height: number;
  /** Raise it when the page has changed and has to be drawn and read again. */
  version?: number;
}

/** The room there is for the pages, in CSS pixels, and how many device pixels one has. */
export interface ViewSize {
  width: number;
  height: number;
  dpr: number;
}

export interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

/**
 * What to draw of a page. `scale` is in device pixels per CSS pixel, `left` and
 * `top` (device pixels) are where the canvas begins on the scaled page: not 0
 * when only the visible part of a large page is drawn. On a 2D context:
 * `context.setTransform(scale, 0, 0, scale, -left, -top)`.
 */
export interface DrawArea {
  scale: number;
  left: number;
  top: number;
}

/** A piece of text on one line in one font. */
export interface TextRun {
  /** In reading order, with its spaces. A `\n` at the end marks the end of a line. */
  text: string;
  /** Top left corner, before the run is turned around this corner. */
  x: number;
  y: number;
  /** Along the line. */
  width: number;
  /** Usually the font size. */
  height: number;
  /** Degrees, clockwise. */
  angle?: number;
  rtl?: boolean;
}

export interface PageText {
  runs: TextRun[];
}

/** A clickable part of a page: an address, or a place in the document. */
export interface PageLink extends Box {
  /** Only `http(s)` and `mailto` addresses become links. */
  url?: string;
  /** Index of the page it leads to. */
  page?: number;
  /** Where on that page, if not at its top. */
  pageY?: number;
}

/**
 * Draws and reads the pages of one document. It must stay the same object as
 * long as the document is the same: a new one makes every page draw again.
 *
 * When `signal` is aborted, the page has scrolled away or is wanted at another
 * size: stop, and reject or resolve, the result is ignored.
 */
export interface PagedSource {
  /**
   * Draw page `index` into `canvas`, which has its size already. The canvas
   * starts transparent; paint the paper too. The first time a page is drawn,
   * the canvas is on screen from the start, so that a source can show a rough
   * picture before the final one.
   */
  draw(index: number, canvas: HTMLCanvasElement, area: DrawArea, signal: AbortSignal): Promise<void>;
  /** Text for selecting and copying; asked for after the page was drawn. */
  text?(index: number, signal: AbortSignal): Promise<PageText>;
  links?(index: number, signal: AbortSignal): Promise<PageLink[]>;
}
