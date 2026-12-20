const CHUNK = 1 << 16;
/** Longest whole number: a sign and the 16 digits a double holds exactly. */
const MAX_NUMBER = 17;

/**
 * Text of plain ASCII as bytes. A big drawing has a million numbers; writing
 * their digits directly saves a string for each.
 */
export class AsciiWriter {
  private chunks: Uint8Array<ArrayBuffer>[] = [];
  private chunk = new Uint8Array(CHUNK);
  private used = 0;

  private room(bytes: number): void {
    if (this.used + bytes <= this.chunk.length) return;
    this.chunks.push(this.chunk.subarray(0, this.used));
    this.chunk = new Uint8Array(Math.max(CHUNK, bytes));
    this.used = 0;
  }

  text(text: string): void {
    this.room(text.length);
    for (let i = 0; i < text.length; i++) this.chunk[this.used++] = text.charCodeAt(i);
  }

  /** A whole number and a space. */
  number(value: number): void {
    this.room(MAX_NUMBER + 1);
    let rest = Math.min(Math.abs(value), Number.MAX_SAFE_INTEGER);
    if (value < 0) this.chunk[this.used++] = 45;
    let digits = 1;
    for (let limit = 10; rest >= limit; limit *= 10) digits++;
    for (let at = this.used + digits - 1; at >= this.used; at--) {
      const next = Math.floor(rest / 10);
      this.chunk[at] = 48 + (rest - next * 10);
      rest = next;
    }
    this.used += digits;
    this.chunk[this.used++] = 32;
  }

  blob(): Blob {
    return new Blob([...this.chunks, this.chunk.subarray(0, this.used)]);
  }
}
