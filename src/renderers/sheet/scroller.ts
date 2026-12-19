/**
 * Browsers cannot scroll elements higher than roughly 16 million pixels, and
 * a full sheet has more at a large zoom. Beyond this many, the scrollbar
 * stands for a longer way than it is.
 */
export const LONGEST = 8_000_000;

/**
 * One direction of scrolling: turns where the browser's scrollbar is into
 * where the sheet is. All in CSS pixels.
 */
export class Scroller {
  private content = 0;
  private view = 0;
  /** What the browser was scrolled to when it was last heard of. */
  private native = 0;
  /** Where the sheet is scrolled to. */
  position = 0;

  resize(content: number, view: number): void {
    this.content = content;
    this.view = view;
    this.position = Math.min(this.position, this.most);
  }

  /** How far the sheet can be scrolled. */
  get most(): number {
    return Math.max(0, this.content - this.view);
  }

  /** Length of the element that the browser scrolls. */
  get length(): number {
    return Math.min(this.content, LONGEST);
  }

  private get nativeMost(): number {
    return Math.max(0, this.length - this.view);
  }

  /** The browser has scrolled. */
  scrolled(native: number): void {
    const step = native - this.native;
    this.native = native;
    if (this.content <= LONGEST) this.position = Math.min(native, this.most);
    else if (native <= 0) this.position = 0;
    else if (native >= this.nativeMost - 1) this.position = this.most;
    // A small step is a wheel or a finger, which should move by just as much.
    else if (Math.abs(step) < this.view * 1.5) this.position = Math.min(this.most, Math.max(0, this.position + step));
    else this.position = (native / this.nativeMost) * this.most;
  }

  /** Scroll the sheet; gives what the browser must be scrolled to. */
  moveTo(position: number): number {
    this.position = Math.min(this.most, Math.max(0, position));
    return this.settled();
  }

  /** Where the browser's scrollbar belongs for the current position. */
  settled(): number {
    this.native = this.content <= LONGEST ? this.position : (this.position / Math.max(1, this.most)) * this.nativeMost;
    return this.native;
  }
}
