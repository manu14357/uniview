import { openTiff } from '../../image/tiffClient';
import type { PictureNeed } from './format';
import { applyEffects, type PictureEffect } from './pictureEffects';
import { makeCanvas } from './surface';

/** A picture ready to be painted. */
export interface Picture {
  source: CanvasImageSource;
  width: number;
  height: number;
}

export interface PictureSource {
  get(picture: number, effects: readonly PictureEffect[]): Picture | undefined;
}

/** A picture as the engine hands it over. */
export interface PictureFile {
  /** MIME type. */
  type: string;
  bytes: Uint8Array<ArrayBuffer>;
  /** Its own size in pixels, if the engine knows it. */
  width?: number;
  height?: number;
}

interface Entry extends Picture {
  /** No larger version can be had. */
  full: boolean;
  /** Versions with changed colours, by what was changed. */
  variants: Map<string, Picture | undefined>;
  used: number;
}

/** Decoded pictures take four bytes for every pixel. */
const MOST_PIXELS = 64 << 20;
/** A picture is decoded again when it is painted this much larger. */
const TOO_SMALL = 1.25;

/**
 * The decoded pictures of one document. `load` before painting; `get` never
 * waits. Pictures are decoded at the size they are painted, and the ones not
 * painted for the longest time are dropped when they take too much memory.
 */
export class PictureStore implements PictureSource {
  private readonly entries = new Map<number, Entry>();
  private readonly loading = new Map<
    number,
    { width: number; height: number; done: Promise<void> }
  >();
  private readonly broken = new Set<number>();
  private clock = 0;
  private closed = false;

  constructor(private readonly fetchPicture: (picture: number) => Promise<PictureFile | null>) {}

  get(picture: number, effects: readonly PictureEffect[]): Picture | undefined {
    const entry = this.entries.get(picture);
    if (!entry) return undefined;
    entry.used = ++this.clock;
    if (!effects.length) return entry;
    const key = JSON.stringify(effects);
    if (!entry.variants.has(key)) entry.variants.set(key, changed(entry, effects));
    return entry.variants.get(key);
  }

  /** Whether everything is there that a list needs at `scale` device pixels per CSS pixel. */
  has(needs: readonly PictureNeed[], scale: number): boolean {
    return needs.every((need) => this.broken.has(need.picture) || this.isEnough(need, scale));
  }

  private isEnough({ picture, width, height }: PictureNeed, scale: number): boolean {
    const entry = this.entries.get(picture);
    if (!entry) return false;
    const wanted = Math.min(width / entry.width, height / entry.height) * scale;
    return entry.full || wanted <= TOO_SMALL;
  }

  /** Get and decode what is missing or too small. Broken pictures stay away and are no error. */
  async load(needs: readonly PictureNeed[], scale: number): Promise<void> {
    this.clock++;
    const now = this.clock;
    for (const { picture } of needs) {
      const entry = this.entries.get(picture);
      if (entry) entry.used = now;
    }
    await Promise.all(needs.map((need) => this.loadOne(need, scale)));
    this.drop(now);
  }

  private loadOne(need: PictureNeed, scale: number): Promise<void> {
    if (this.closed || this.broken.has(need.picture) || this.isEnough(need, scale))
      return Promise.resolve();
    const width = need.width * scale;
    const height = need.height * scale;
    const running = this.loading.get(need.picture);
    if (running && running.width >= width && running.height >= height) return running.done;
    const done = this.decode(need.picture, width, height).finally(() => {
      if (this.loading.get(need.picture)?.done === done) this.loading.delete(need.picture);
    });
    this.loading.set(need.picture, { width, height, done });
    return done;
  }

  private async decode(picture: number, width: number, height: number): Promise<void> {
    let file: PictureFile | null;
    try {
      file = await this.fetchPicture(picture);
    } catch {
      return; // the engine was restarted or the document closed: it may be asked again
    }
    const decoded = file && (await decodePicture(file, width, height).catch(() => null));
    if (!decoded) {
      this.broken.add(picture);
      return;
    }
    if (this.closed) {
      release(decoded);
      return;
    }
    const before = this.entries.get(picture);
    if (before) release(before);
    this.entries.set(picture, { ...decoded, variants: new Map(), used: ++this.clock });
  }

  /** Forget the oldest pictures above the limit, but none used at `now` or later. */
  private drop(now: number) {
    const oldest = [...this.entries].sort(([, a], [, b]) => a.used - b.used);
    let pixels = oldest.reduce((sum, [, e]) => sum + e.width * e.height * (1 + e.variants.size), 0);
    for (const [picture, entry] of oldest) {
      if (pixels <= MOST_PIXELS || entry.used >= now) return;
      pixels -= entry.width * entry.height * (1 + entry.variants.size);
      release(entry);
      this.entries.delete(picture);
    }
  }

  close() {
    this.closed = true;
    for (const entry of this.entries.values()) release(entry);
    this.entries.clear();
  }
}

function release({ source }: Picture) {
  if (typeof ImageBitmap !== 'undefined' && source instanceof ImageBitmap) source.close();
}

function changed(
  { source, width, height }: Picture,
  effects: readonly PictureEffect[],
): Picture | undefined {
  const context = makeCanvas(width, height, { willReadFrequently: true });
  if (!context) return undefined;
  context.drawImage(source, 0, 0, width, height);
  const pixels = context.getImageData(0, 0, width, height);
  applyEffects(pixels.data, effects);
  context.putImageData(pixels, 0, 0);
  return { source: context.canvas, width, height };
}

/** Decode a picture, no larger than it is painted. */
export async function decodePicture(
  { type, bytes, width, height }: PictureFile,
  wantedWidth: number,
  wantedHeight: number,
): Promise<Picture & { full: boolean }> {
  if (type === 'image/tiff') return decodeTiff(bytes);
  const blob = new Blob([bytes], { type });
  if (type === 'image/svg+xml') return decodeSvg(blob, wantedWidth, wantedHeight);
  if (width && height) {
    const shrink = Math.max(wantedWidth / width, wantedHeight / height);
    if (shrink < 0.75) {
      const size = {
        resizeWidth: Math.max(1, Math.ceil(width * shrink)),
        resizeHeight: Math.max(1, Math.ceil(height * shrink)),
      };
      const source = await createImageBitmap(blob, { ...size, resizeQuality: 'medium' });
      return { source, width: source.width, height: source.height, full: false };
    }
  }
  const source = await createImageBitmap(blob);
  return { source, width: source.width, height: source.height, full: true };
}

/** Browsers do not know TIFF; the engine of the image viewer reads it. It is loaded with the first such picture. */
async function decodeTiff(bytes: Uint8Array) {
  const file = await openTiff(bytes.slice().buffer);
  file.close();
  const { width, height, rgba } = file.first;
  const context = makeCanvas(width, height);
  if (!context) throw new Error('No memory for this picture.');
  context.putImageData(new ImageData(rgba, width, height), 0, 0);
  return { source: context.canvas, width, height, full: true };
}

/** A drawing, painted once at the size it is needed. As an image it runs no scripts and loads nothing. */
async function decodeSvg(blob: Blob, wantedWidth: number, wantedHeight: number) {
  const url = URL.createObjectURL(blob);
  try {
    const image = new Image();
    image.src = url;
    await image.decode();
    const limit = Math.min(1, 4096 / Math.max(wantedWidth, wantedHeight));
    const width = Math.max(1, Math.ceil(wantedWidth * limit));
    const height = Math.max(1, Math.ceil(wantedHeight * limit));
    const context = makeCanvas(width, height);
    if (!context) throw new Error('No memory for this picture.');
    context.drawImage(image, 0, 0, width, height);
    return { source: context.canvas, width, height, full: limit < 1 };
  } finally {
    URL.revokeObjectURL(url);
  }
}
