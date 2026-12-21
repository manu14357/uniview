import { axesOf, type Axes } from './axis';
import { contains, Merges } from './merges';
import { DrawingStore, type DrawingEngine } from './drawingStore';
import { drawingBox } from './paint/drawings';
import { GridPainter, headSizes, panesOf, type Scene } from './paint/GridPainter';
import { readPalette } from './paint/palette';
import {
  columnName,
  MAX_COLS,
  type CellLink,
  type CellLook,
  type CellRange,
  type SheetPage,
  type TileData,
} from './protocol';
import { Scroller } from './scroller';
import { extendTo, moveSelection, selectCell, selectColumns, selectRange, selectRows, type Selection } from './selection';
import { readTile, TileStore } from './tiles';

/** What the grid needs from outside. */
export interface GridSource extends DrawingEngine {
  /** Cells of blocks, given as pairs of first row and column; `known` looks are not sent again. */
  tiles(places: number[], known: number): Promise<TileData[]>;
  cell(row: number, col: number): Promise<string>;
  /** `maxRows`: how many rows the sheet can have. */
  onSelect(selection: Selection | null, maxRows: number): void;
  onCopy(range: CellRange): void;
  onLink(link: { url?: string; place?: string }): void;
  onZoom(factor: number): void;
}

/** What can be under the pointer. */
type Hit =
  | { kind: 'cell'; row: number; col: number }
  | { kind: 'row'; row: number }
  | { kind: 'column'; col: number }
  | { kind: 'corner' }
  | { kind: 'drawing'; url: string };

/** Empty rows and columns after the last ones in use. */
const SPARE = { rows: 30, cols: 8 };
/** Blocks this near to the view are loaded as well. */
const NEAR = { rows: 24, cols: 6 };

/** Shows one sheet on a canvas, in an element that scrolls. */
export class GridView {
  readonly element = document.createElement('div');
  private readonly sizer = document.createElement('div');
  private readonly canvas = document.createElement('canvas');
  private readonly tip = document.createElement('div');
  private readonly activeRow = document.createElement('div');
  private readonly activeCell = document.createElement('div');
  private readonly painter: GridPainter;
  private readonly observer: ResizeObserver;

  private page: SheetPage | null = null;
  private axes!: Axes;
  private merges = new Merges(new Uint32Array());
  private tiles = new TileStore();
  private looks: CellLook[] = [];
  private readonly drawings: DrawingStore;
  private palette;
  private selection: Selection | null = null;
  private zoom = 1;
  /** Screen pixels in a CSS pixel. */
  private ratio = 1;
  private size = { width: 0, height: 0 };
  private readonly across = new Scroller();
  private readonly down = new Scroller();
  /** Rows and columns that the scrollbars reach. */
  private reach = { rows: 0, cols: 0 };
  private frame = 0;
  private drag: { pointer: number; hit: Hit; x: number; y: number } | null = null;
  private settling = 0;
  private isGone = false;

  constructor(
    host: HTMLElement,
    private readonly source: GridSource,
  ) {
    const { element, sizer, canvas, tip, activeRow, activeCell } = this;
    element.className = 'uv-grid';
    element.tabIndex = 0;
    element.setAttribute('role', 'grid');
    element.setAttribute('aria-readonly', 'true');
    element.setAttribute('aria-multiselectable', 'true');
    sizer.className = 'uv-grid-sizer';
    canvas.className = 'uv-grid-canvas';
    tip.className = 'uv-grid-note';
    tip.hidden = true;
    activeRow.className = 'uv-grid-active';
    activeRow.setAttribute('role', 'row');
    activeCell.setAttribute('role', 'gridcell');
    activeCell.id = `uv-cell-${Math.random().toString(36).slice(2)}`;
    activeRow.append(activeCell);
    sizer.append(canvas);
    element.append(sizer, activeRow);
    host.append(element, tip);
    this.painter = new GridPainter(canvas.getContext('2d', { alpha: false })!);
    this.palette = readPalette(element);
    this.drawings = new DrawingStore(source, () => this.invalidate());
    this.observer = new ResizeObserver(() => this.measure());
    this.observer.observe(element);
    this.listen();
    this.measure();
  }

  destroy(): void {
    this.isGone = true;
    cancelAnimationFrame(this.frame);
    clearTimeout(this.settling);
    this.observer.disconnect();
    window.removeEventListener('resize', this.measure);
    this.drawings.close();
    // Give the memory back at once.
    this.canvas.width = this.canvas.height = 0;
    this.element.remove();
    this.tip.remove();
  }

  // ---------- What is shown ----------

  /** Show a sheet from its beginning. `looks` grows as blocks arrive. */
  show(page: SheetPage, tiles: TileData[], read: number, looks: CellLook[]): void {
    this.looks = looks;
    this.tiles = new TileStore();
    this.tiles.read = read;
    this.page = page;
    this.selection = null;
    this.merges = new Merges(page.merges);
    this.element.dir = page.head.rightToLeft ? 'rtl' : 'ltr';
    const { sizes, ...reach } = this.ends(page);
    this.reach = reach;
    this.drawings.show(page.head.drawings, sizes);
    this.add(tiles);
    this.across.position = this.down.position = 0;
    this.layOut();
    this.scrollTo(0, 0);
    this.paintNow();
  }

  /** More of the sheet is read; `page` is there when that is all of it. */
  grow(read: number, page?: SheetPage): void {
    this.tiles.read = read;
    if (page) {
      const anchor = this.anchor();
      this.page = page;
      this.merges = new Merges(page.merges);
      const ends = this.ends(page);
      this.drawings.grow(page.head.drawings, ends.sizes);
      this.reach = { rows: ends.rows, cols: Math.max(ends.cols, this.reach.cols) };
      this.layOut();
      this.restore(anchor);
    }
    this.invalidate();
  }

  /** Looks and pictures that are known mean nothing any more: ask for all that is in view again. */
  renew(looks: CellLook[]): void {
    const { read } = this.tiles;
    this.looks = looks;
    this.tiles = new TileStore();
    this.tiles.read = read;
    this.drawings.renew();
    this.invalidate();
  }

  setZoom(zoom: number): void {
    if (zoom === this.zoom) return;
    const anchor = this.anchor();
    this.zoom = zoom;
    this.layOut();
    this.restore(anchor);
    if (this.page) this.paintNow();
  }

  /** The theme of the viewer has changed. */
  refreshTheme(): void {
    this.palette = readPalette(this.element);
    this.invalidate();
  }

  select(range: CellRange): void {
    this.setSelection(selectRange(this.merges, range));
  }

  focus(): void {
    this.element.focus({ preventScroll: true });
  }

  private add(tiles: TileData[]): void {
    for (const tile of tiles) this.tiles.put(readTile(tile, this.looks));
  }

  /** Rows and columns worth scrolling to. */
  private ends({ head, heights }: SheetPage): { rows: number; cols: number; sizes: [number, number][] } {
    let [rows, cols] = [head.drawnRows, head.drawnCols];
    const axes = axesOf({ head, heights } as SheetPage, 1);
    const sizes = head.drawings.map((drawing): [number, number] => {
      const [x, y, width, height] = drawingBox(drawing, axes, 1);
      rows = Math.max(rows, axes.rows.at(y + height) + 1);
      cols = Math.max(cols, axes.cols.at(x + width) + 1);
      return [width, height];
    });
    return { rows: Math.min(head.maxRows, rows + SPARE.rows), cols: Math.min(MAX_COLS, cols + SPARE.cols), sizes };
  }

  // ---------- Sizes and scrolling ----------

  private get maxRows(): number {
    return this.page?.head.maxRows ?? 0;
  }

  private get scale(): number {
    return this.zoom * this.ratio;
  }

  private readonly measure = () => {
    const { clientWidth: width, clientHeight: height } = this.element;
    const ratio = window.devicePixelRatio || 1;
    if (width === this.size.width && height === this.size.height && ratio === this.ratio) return;
    const anchor = this.anchor();
    this.size = { width, height };
    this.ratio = ratio;
    this.canvas.width = Math.round(width * ratio);
    this.canvas.height = Math.round(height * ratio);
    this.canvas.style.width = `${width}px`;
    this.canvas.style.height = `${height}px`;
    this.painter.reset();
    this.layOut();
    this.restore(anchor);
    if (this.page) this.paintNow();
  };

  private heads(): { width: number; height: number } {
    return this.page?.head.headings ? headSizes(this.reach.rows - 1, this.scale) : { width: 0, height: 0 };
  }

  /** Frozen rows and columns, unless they would leave no room for the others. */
  private frozen(): { rows: number; cols: number } {
    const [rows, cols] = this.page?.head.frozen ?? [0, 0];
    const fits = (size: number, room: number) => size * 1.2 < room;
    return {
      rows: fits(this.axes.rows.start(rows), this.canvas.height) ? rows : 0,
      cols: fits(this.axes.cols.start(cols), this.canvas.width) ? cols : 0,
    };
  }

  private layOut(): void {
    if (!this.page) return;
    this.axes = axesOf(this.page, this.scale);
    const { rows, cols } = this.axes;
    const heads = this.heads();
    const { width, height } = this.size;
    this.across.resize((heads.width + cols.start(this.reach.cols)) / this.ratio, width);
    this.down.resize((heads.height + rows.start(this.reach.rows)) / this.ratio, height);
    this.sizer.style.width = `${Math.max(width, this.across.length)}px`;
    this.sizer.style.height = `${Math.max(height, this.down.length)}px`;
    this.element.setAttribute('aria-rowcount', String(this.page.head.rows));
    this.element.setAttribute('aria-colcount', String(this.page.head.cols));
  }

  /** The cell at the top left, to find it again after sizes have changed. */
  private anchor(): { row: number; col: number; x: number; y: number } | null {
    if (!this.page || !this.axes) return null;
    const { rows, cols } = this.axes;
    const [x, y] = [this.across.position * this.ratio, this.down.position * this.ratio];
    const frozen = this.frozen();
    const row = rows.at(y + rows.start(frozen.rows));
    const col = cols.at(x + cols.start(frozen.cols));
    return {
      row,
      col,
      y: (y + rows.start(frozen.rows) - rows.start(row)) / (rows.size(row) || 1),
      x: (x + cols.start(frozen.cols) - cols.start(col)) / (cols.size(col) || 1),
    };
  }

  private restore(anchor: ReturnType<GridView['anchor']>): void {
    if (!anchor || !this.page) return;
    const { rows, cols } = this.axes;
    const frozen = this.frozen();
    const x = cols.start(anchor.col) + anchor.x * cols.size(anchor.col) - cols.start(frozen.cols);
    const y = rows.start(anchor.row) + anchor.y * rows.size(anchor.row) - rows.start(frozen.rows);
    this.scrollTo(x / this.ratio, y / this.ratio);
  }

  private scrollTo(x: number, y: number): void {
    const left = this.across.moveTo(x);
    this.element.scrollTop = this.down.moveTo(y);
    this.element.scrollLeft = this.page?.head.rightToLeft ? -left : left;
    this.invalidate();
  }

  /** Let the scrollbars reach the cell, then scroll until it is in view. */
  private reveal(row: number, col: number): void {
    const rows = Math.min(this.maxRows, Math.max(this.reach.rows, row + SPARE.rows));
    const cols = Math.min(MAX_COLS, Math.max(this.reach.cols, col + SPARE.cols));
    if (rows !== this.reach.rows || cols !== this.reach.cols) {
      this.reach = { rows, cols };
      this.layOut();
    }
    const heads = this.heads();
    const frozen = this.frozen();
    const along = (axis: Axes['rows'], at: number, fixed: number, head: number, room: number, position: number) => {
      if (at < fixed) return position;
      const edge = axis.start(fixed);
      const view = room - head - edge;
      const [start, end] = [axis.start(at) - edge, axis.start(at + 1) - edge];
      if (start < position || end - start > view) return start;
      return end > position + view ? end - view : position;
    };
    const { ratio, canvas } = this;
    const x = along(this.axes.cols, col, frozen.cols, heads.width, canvas.width, this.across.position * ratio);
    const y = along(this.axes.rows, row, frozen.rows, heads.height, canvas.height, this.down.position * ratio);
    if (x !== this.across.position * ratio || y !== this.down.position * ratio) this.scrollTo(x / ratio, y / ratio);
  }

  // ---------- Painting ----------

  invalidate(): void {
    if (!this.frame && !this.isGone) this.frame = requestAnimationFrame(this.paintNow);
  }

  private scene(): Scene {
    const { canvas, ratio, page } = this;
    return {
      width: canvas.width,
      height: canvas.height,
      scale: this.scale,
      heads: this.heads(),
      scroll: { x: Math.round(this.across.position * ratio), y: Math.round(this.down.position * ratio) },
      frozen: this.frozen(),
      axes: this.axes,
      head: page!.head,
      merges: this.merges,
      tiles: this.tiles,
      looks: this.looks,
      palette: this.palette,
      selection: this.selection,
      drawings: this.drawings,
    };
  }

  private readonly paintNow = () => {
    cancelAnimationFrame(this.frame);
    this.frame = 0;
    if (!this.page || !this.canvas.width || !this.canvas.height || this.isGone) return;
    const scene = this.scene();
    this.painter.paint(scene);
    this.load(scene);
    this.drawings.load(scene.scale);
  };

  /** Ask for the blocks that are in view or near it. */
  private load(scene: Scene): void {
    const { tiles, looks } = this;
    const places = new Set<string>();
    const wanted: number[] = [];
    const ask = (area: CellRange) => {
      for (const found = tiles.missing(area.r0, area.c0, area.r1, area.c1); found.length; ) {
        const [row, col] = found.splice(0, 2);
        const key = `${row}:${col}`;
        if (!places.has(key)) wanted.push(row, col);
        places.add(key);
      }
    };
    const areas = panesOf(scene).map(({ area }) => area);
    areas.forEach(ask);
    for (const { r0, c0, r1, c1 } of areas) {
      ask({
        r0: Math.max(0, r0 - NEAR.rows),
        c0: Math.max(0, c0 - NEAR.cols),
        r1: Math.min(this.maxRows - 1, r1 + NEAR.rows),
        c1: Math.min(MAX_COLS - 1, c1 + NEAR.cols),
      });
    }
    if (!wanted.length) return;
    this.source.tiles(wanted, looks.length).then(
      (found) => {
        if (tiles !== this.tiles || this.isGone) return; // another sheet is shown
        this.add(found);
        this.announce();
        this.invalidate();
      },
      () => tiles.forget(wanted),
    );
  }

  // ---------- Selection ----------

  private setSelection(selection: Selection | null): void {
    this.selection = selection;
    if (selection) this.reveal(selection.row === this.maxRows - 1 ? selection.active.r0 : selection.row, selection.col === MAX_COLS - 1 ? selection.active.c0 : selection.col);
    this.source.onSelect(selection, this.maxRows);
    this.announce();
    this.invalidate();
  }

  /** Put the active cell into the page for screen readers. */
  private announce(): void {
    const { selection, activeCell, element } = this;
    if (!selection) {
      element.removeAttribute('aria-activedescendant');
      return;
    }
    const { r0: row, c0: col } = selection.active;
    const text = this.textAt(row, col);
    const link = this.linkAt(row, col);
    const content = document.createElement(link?.url ? 'a' : 'span');
    content.textContent = `${text || 'empty'}, ${columnName(col)}${row + 1}`;
    if (link?.url) {
      content.setAttribute('href', link.url);
      content.setAttribute('target', '_blank');
      content.setAttribute('rel', 'noopener noreferrer');
      (content as HTMLAnchorElement).tabIndex = -1;
    }
    activeCell.replaceChildren(content);
    this.activeRow.setAttribute('aria-rowindex', String(row + 1));
    activeCell.setAttribute('aria-colindex', String(col + 1));
    activeCell.setAttribute('aria-selected', 'true');
    element.setAttribute('aria-activedescendant', activeCell.id);
  }

  private textAt(row: number, col: number): string {
    const text = this.tiles.at(row, col)?.rows.get(row)?.find((cell) => cell.col === col)?.text ?? '';
    // Marks of number formats: a space as wide as the next character, or a filling character.
    // eslint-disable-next-line no-control-regex
    return text.replace(/\u0002[^]/gu, '').replace(/\u0001[^]/gu, ' ').trim();
  }

  private linkAt(row: number, col: number): CellLink | undefined {
    const anchor = this.merges.at(row, col) ?? { r0: row, c0: col };
    return this.tiles.at(anchor.r0, anchor.c0)?.links.find((link) => contains(link.range, anchor.r0, anchor.c0));
  }

  // ---------- Pointer and keyboard ----------

  private hit(event: MouseEvent): Hit {
    const bounds = this.element.getBoundingClientRect();
    const isMirrored = this.page!.head.rightToLeft;
    const across = isMirrored ? this.canvas.getBoundingClientRect().right - event.clientX : event.clientX - bounds.left;
    const [px, py] = [across * this.ratio, (event.clientY - bounds.top) * this.ratio];
    const heads = this.heads();
    const frozen = this.frozen();
    const { rows, cols } = this.axes;
    const along = (axis: Axes['rows'], at: number, fixed: number, scroll: number) => {
      const inside = Math.max(0, at);
      return inside < axis.start(fixed) ? inside : inside + scroll;
    };
    const x = along(cols, px - heads.width, frozen.cols, this.across.position * this.ratio);
    const y = along(rows, py - heads.height, frozen.rows, this.down.position * this.ratio);
    const [row, col] = [rows.at(y), cols.at(x)];
    if (px < heads.width && py < heads.height) return { kind: 'corner' };
    if (py < heads.height) return { kind: 'column', col };
    if (px < heads.width) return { kind: 'row', row };
    for (const drawing of this.page!.head.drawings) {
      if (!drawing.url) continue;
      const [left, top, width, height] = drawingBox(drawing, this.axes, this.scale);
      if (x >= left && x < left + width && y >= top && y < top + height) return { kind: 'drawing', url: drawing.url };
    }
    return { kind: 'cell', row, col };
  }

  private listen(): void {
    const { element, canvas } = this;
    window.addEventListener('resize', this.measure);
    element.addEventListener('scroll', this.onScroll, { passive: true });
    element.addEventListener('keydown', this.onKeyDown);
    element.addEventListener('wheel', this.onWheel, { passive: false });
    canvas.addEventListener('pointerdown', this.onPointerDown);
    canvas.addEventListener('pointermove', this.onPointerMove);
    canvas.addEventListener('pointerup', this.onPointerUp);
    canvas.addEventListener('pointercancel', () => (this.drag = null));
    canvas.addEventListener('pointerleave', () => (this.tip.hidden = true));
  }

  private readonly onScroll = () => {
    this.across.scrolled(Math.abs(this.element.scrollLeft));
    this.down.scrolled(this.element.scrollTop);
    this.tip.hidden = true;
    this.invalidate();
    // On a very long sheet the scrollbar is put right once scrolling is over.
    clearTimeout(this.settling);
    this.settling = window.setTimeout(() => {
      const top = this.down.settled();
      if (Math.abs(top - this.element.scrollTop) > 1) this.element.scrollTop = top;
    }, 200);
  };

  private readonly onWheel = (event: WheelEvent) => {
    if (event.ctrlKey) {
      event.preventDefault();
      this.source.onZoom(Math.exp(-Math.max(-50, Math.min(50, event.deltaY)) / 200));
    } else if (event.deltaY > 0 && this.down.position >= this.down.most - 1 && this.reach.rows < this.maxRows) {
      // There are always more rows.
      this.reach.rows = Math.min(this.maxRows, this.reach.rows + SPARE.rows);
      this.layOut();
    }
  };

  private readonly onPointerDown = (event: PointerEvent) => {
    if (!this.page || event.button !== 0) return;
    this.focus();
    const hit = this.hit(event);
    this.drag = { pointer: event.pointerId, hit, x: event.clientX, y: event.clientY };
    if (event.pointerType === 'touch') return; // a finger scrolls; it selects when it is lifted
    event.preventDefault(); // no text is selected meanwhile
    this.canvas.setPointerCapture(event.pointerId);
    this.pick(hit, event.shiftKey);
  };

  private pick(hit: Hit, isExtending: boolean): void {
    const { selection, merges } = this;
    if (hit.kind === 'corner') this.setSelection(selectRange(merges, { r0: 0, c0: 0, r1: this.maxRows - 1, c1: MAX_COLS - 1 }));
    else if (hit.kind === 'row') this.setSelection(selectRows(isExtending && selection ? selection.active.r0 : hit.row, hit.row));
    else if (hit.kind === 'column') this.setSelection(selectColumns(isExtending && selection ? selection.active.c0 : hit.col, hit.col, this.maxRows));
    else if (hit.kind === 'cell') {
      this.setSelection(isExtending && selection ? extendTo(selection, merges, hit.row, hit.col) : selectCell(merges, hit.row, hit.col));
    }
  }

  private readonly onPointerMove = (event: PointerEvent) => {
    if (!this.page) return;
    const hit = this.hit(event);
    const { drag, selection } = this;
    if (!drag || drag.pointer !== event.pointerId || event.pointerType === 'touch') {
      this.hover(hit, event);
      return;
    }
    if (!selection) return;
    if (drag.hit.kind === 'cell' && Math.hypot(event.clientX - drag.x, event.clientY - drag.y) > 3) {
      const { row, col } = hit.kind === 'cell' ? hit : { row: hit.kind === 'row' ? hit.row : selection.row, col: hit.kind === 'column' ? hit.col : selection.col };
      if (row !== selection.row || col !== selection.col) this.setSelection(extendTo(selection, this.merges, row, col));
    } else if (drag.hit.kind === 'row' && 'row' in hit) this.setSelection(selectRows(drag.hit.row, hit.row));
    else if (drag.hit.kind === 'column' && 'col' in hit) this.setSelection(selectColumns(drag.hit.col, hit.col, this.maxRows));
  };

  private readonly onPointerUp = (event: PointerEvent) => {
    const { drag } = this;
    this.drag = null;
    if (!drag || Math.hypot(event.clientX - drag.x, event.clientY - drag.y) > 5) return;
    if (event.pointerType === 'touch') this.pick(drag.hit, false);
    if (event.shiftKey) return;
    if (drag.hit.kind === 'drawing') this.source.onLink({ url: drag.hit.url });
    if (drag.hit.kind !== 'cell') return;
    const link = this.linkAt(drag.hit.row, drag.hit.col);
    if (link) this.source.onLink(link);
  };

  /** Show the comment of the cell under the pointer, and where its link leads. */
  private hover(hit: Hit, event: PointerEvent): void {
    const { tip, canvas } = this;
    const link = hit.kind === 'cell' ? this.linkAt(hit.row, hit.col) : hit.kind === 'drawing' ? hit : undefined;
    canvas.style.cursor = link ? 'pointer' : hit.kind === 'cell' ? 'cell' : 'default';
    canvas.title = link ? (('tip' in link && link.tip) || link.url || ('place' in link && link.place) || '') : '';
    const at = hit.kind === 'cell' ? (this.merges.at(hit.row, hit.col) ?? { r0: hit.row, c0: hit.col }) : null;
    const note = at && this.tiles.at(at.r0, at.c0)?.notes.find((n) => n.row === at.r0 && n.col === at.c0);
    tip.hidden = !note;
    if (!note) return;
    const author = document.createElement('strong');
    author.textContent = note.author;
    tip.replaceChildren(...(note.author ? [author] : []), document.createTextNode(note.text));
    const bounds = this.element.getBoundingClientRect();
    const { offsetWidth: width, offsetHeight: height } = tip;
    const x = event.clientX - bounds.left + 14;
    const y = event.clientY - bounds.top + 14;
    tip.style.left = `${x + width > bounds.width ? Math.max(0, x - width - 28) : x}px`;
    tip.style.top = `${y + height > bounds.height ? Math.max(0, y - height - 28) : y}px`;
  }

  private readonly onKeyDown = (event: KeyboardEvent) => {
    if (!this.page || event.altKey) return;
    const isFar = event.ctrlKey || event.metaKey;
    if (isFar && event.key.toLowerCase() === 'c') {
      if (!this.selection) return;
      event.preventDefault();
      this.source.onCopy(this.selection.range);
      return;
    }
    const { head } = this.page;
    const { rows } = this.axes;
    const selection = moveSelection({ key: event.key, shiftKey: event.shiftKey, isFar }, this.selection, {
      axes: this.axes,
      merges: this.merges,
      rows: head.rows,
      cols: head.cols,
      pageRows: Math.max(1, rows.at(this.down.position * this.ratio + this.canvas.height) - rows.at(this.down.position * this.ratio) - 2),
      hasText: (row, col) => !!this.textAt(row, col),
    });
    if (!selection) return;
    event.preventDefault();
    event.stopPropagation(); // Page Down turns to the next sheet otherwise
    this.setSelection(selection);
  };
}
