import { picturesOf, PictureStore, type DisplayList, type PictureFile } from '../office/painter';
import type { DrawingSource } from './paint/drawings';
import type { SheetDrawing } from './protocol';

export interface DrawingEngine {
  /** Display lists of drawings: three numbers for each, its own and its width and height. */
  drawings(wanted: number[]): Promise<DisplayList[]>;
  picture(number: number): Promise<PictureFile | null>;
}

interface Known {
  size: [number, number];
  list: DisplayList | null;
}

/**
 * The pictures, shapes and charts of the sheet that is shown. They are asked
 * for when they come into view, all those of one painting together.
 */
export class DrawingStore implements DrawingSource {
  list: SheetDrawing[] = [];
  sizes: [number, number][] = [];
  pictures: PictureStore;
  private known = new Map<number, Known>();
  private wanted: number[] = [];
  private seen = new Set<DisplayList>();
  private closed = false;

  constructor(
    private readonly engine: DrawingEngine,
    private readonly onChange: () => void,
  ) {
    this.pictures = new PictureStore((number) => engine.picture(number));
  }

  /** Another engine answers now, which has other numbers for the pictures. */
  renew(): void {
    this.pictures.close();
    this.pictures = new PictureStore((number) => this.engine.picture(number));
    this.known = new Map();
    this.wanted = [];
    this.seen.clear();
  }

  /** Another sheet is shown. */
  show(list: SheetDrawing[], sizes: [number, number][]): void {
    this.known = new Map();
    this.grow(list, sizes);
  }

  /** More of the same sheet is there, which may change sizes. */
  grow(list: SheetDrawing[], sizes: [number, number][]): void {
    this.list = list;
    this.sizes = sizes;
  }

  get(number: number): DisplayList | null {
    const [width, height] = this.sizes[number];
    const known = this.known.get(number);
    if (known?.size[0] !== width || known.size[1] !== height) {
      // Until the new one is there, the one for the old size is good enough.
      this.known.set(number, { size: [width, height], list: known?.list ?? null });
      this.wanted.push(number, width, height);
    }
    if (known?.list) this.seen.add(known.list);
    return known?.list ?? null;
  }

  /** Everything is painted: ask for what was missing. */
  load(scale: number): void {
    const { wanted, known } = this;
    this.wanted = [];
    if (wanted.length) {
      this.engine.drawings(wanted).then(
        (lists) => {
          if (known !== this.known || this.closed) return; // another sheet is shown
          lists.forEach((list, i) => {
            const entry = known.get(wanted[i * 3]);
            if (entry?.size[0] === wanted[i * 3 + 1] && entry.size[1] === wanted[i * 3 + 2]) entry.list = list;
          });
          this.onChange();
        },
        () => {
          for (let i = 0; i < wanted.length; i += 3) known.delete(wanted[i]);
        },
      );
    }
    const needs = [...this.seen].flatMap(picturesOf);
    this.seen.clear();
    if (this.pictures.has(needs, scale)) return;
    void this.pictures.load(needs, scale).then(() => this.closed || this.onChange());
  }

  close(): void {
    this.closed = true;
    this.pictures.close();
  }
}
