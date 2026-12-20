import type { SupportedFormat } from '../../core/types';

const MIME: Partial<Record<SupportedFormat, string>> = {
  png: 'image/png',
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  gif: 'image/gif',
  webp: 'image/webp',
  bmp: 'image/bmp',
  avif: 'image/avif',
  ico: 'image/x-icon',
  svg: 'image/svg+xml',
};

/** A picture the browser shows by itself. Close it when it is no longer shown. */
export interface Picture {
  url: string;
  width: number;
  height: number;
  /** Drawn from shapes: sharp at every size. */
  isVector: boolean;
  close: () => void;
}

/**
 * The size an SVG file asks for with its `viewBox` when it gives no other.
 * Browsers then take 300 × 150 pixels, or none.
 */
export function viewBoxSize(svg: string): { width: number; height: number } | null {
  const root = /<svg\b[^>]*>/i.exec(svg)?.[0] ?? '';
  const attribute = (name: string) => new RegExp(`\\s${name}\\s*=\\s*["']([^"']*)["']`, 'i').exec(root)?.[1].trim();
  const isLength = (value?: string) => !!value && /^\d*\.?\d+(px|pt|pc|mm|cm|in|em|ex)?$/i.test(value) && parseFloat(value) > 0;
  if (isLength(attribute('width')) && isLength(attribute('height'))) return null;
  const box = attribute('viewBox')?.split(/[\s,]+/).map(Number);
  if (box?.length !== 4 || !(box[2] > 0 && box[3] > 0)) return null;
  // Many are drawn on a tiny or a huge grid; their shape counts, not its numbers.
  const scale = Math.min(1, 4096 / Math.max(box[2], box[3])) * Math.max(1, 256 / Math.max(box[2], box[3]));
  return { width: box[2] * scale, height: box[3] * scale };
}

/** iPhones name photos `.heic`, but they arrive as `.jpg` too. */
function isHeic(data: ArrayBuffer): boolean {
  const name = String.fromCharCode(...new Uint8Array(data, 0, Math.min(12, data.byteLength)));
  return /^.{4}ftyp(hei[cfmsx]|hev[cmsx]|mif1|msf1)/s.test(name);
}

/** The beginning of an SVG file as text. Some programs write it as UTF-16. */
function svgText(data: ArrayBuffer): string {
  const bytes = new Uint8Array(data);
  const encoding = bytes[0] === 0xff && bytes[1] === 0xfe ? 'utf-16le' : bytes[0] === 0xfe && bytes[1] === 0xff ? 'utf-16be' : 'utf-8';
  return new TextDecoder(encoding).decode(bytes.subarray(0, 65536));
}

/**
 * An SVG cut out of a web page often lacks the line that says it is one, which
 * browsers insist on in a file. Null when that is not what is missing.
 */
export function withNamespace(svg: string): string | null {
  const root = /<svg(?=[\s>/])[^>]*>/i.exec(svg)?.[0];
  if (!root || /\sxmlns\s*=/.test(root)) return null;
  return svg.replace('<svg', '<svg xmlns="http://www.w3.org/2000/svg"');
}

async function load(data: BlobPart, type: string): Promise<{ url: string; image: HTMLImageElement }> {
  const url = URL.createObjectURL(new Blob([data], { type }));
  const image = new Image();
  try {
    await new Promise((resolve, reject) => {
      image.onload = resolve;
      image.onerror = reject;
      image.src = url;
    });
    return { url, image };
  } catch (error) {
    URL.revokeObjectURL(url);
    throw error;
  }
}

/** Let the browser read a picture. Scripts and links to other files in an SVG do not work this way. */
export async function openPicture(data: ArrayBuffer, format: SupportedFormat): Promise<Picture> {
  const isVector = format === 'svg';
  const type = MIME[format] ?? '';
  const opened = await load(data, type).catch((error: unknown) => {
    const repaired = isVector && withNamespace(new TextDecoder().decode(data));
    if (repaired) return load(repaired, type);
    throw error;
  }).catch(() => {
    if (!data.byteLength) throw new Error('This file is empty.');
    if (isHeic(data)) throw new Error('This is a HEIC photo, which this browser cannot show. Save it as JPEG.');
    throw new Error(`This ${format.toUpperCase()} image is damaged, or of a kind this browser cannot show.`);
  });
  const { url, image } = opened;
  const size = isVector ? viewBoxSize(svgText(data)) : null;
  return {
    url,
    close: () => URL.revokeObjectURL(url),
    isVector,
    width: size?.width || image.naturalWidth || 300,
    height: size?.height || image.naturalHeight || 150,
  };
}
