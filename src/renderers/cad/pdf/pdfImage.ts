import type { PdfFile } from './pdfFile';

/** Rows read at a time, so that a big picture is not in memory twice. */
const ROWS = 256;

/** Colours of a strip of RGBA pixels, each row as the difference to the one above, which packs far better. */
export function packRows(rgba: Uint8ClampedArray, width: number, above: Uint8Array): Uint8Array<ArrayBuffer> {
  const rowBytes = width * 3;
  const height = rgba.length / (width * 4);
  const out = new Uint8Array(height * (rowBytes + 1));
  let from = 0;
  let to = 0;
  for (let y = 0; y < height; y++) {
    out[to++] = 2; // The "up" filter of PNG.
    for (let i = 0; i < rowBytes; i += 3) {
      for (let k = 0; k < 3; k++) {
        const value = rgba[from + k];
        out[to++] = value - above[i + k];
        above[i + k] = value;
      }
      from += 4;
    }
  }
  return out;
}

/** Add what is on an opaque canvas to the file, without loss. */
export async function addPicture(file: PdfFile, canvas: HTMLCanvasElement): Promise<number> {
  const { width, height } = canvas;
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error('Could not read the picture of the drawing.');
  const above = new Uint8Array(width * 3);
  const strips: Blob[] = [];
  for (let y = 0; y < height; y += ROWS) {
    const { data } = ctx.getImageData(0, y, width, Math.min(ROWS, height - y));
    strips.push(new Blob([packRows(data, width, above)]));
  }
  return file.addStream(
    `/Type /XObject /Subtype /Image /Width ${width} /Height ${height} /ColorSpace /DeviceRGB /BitsPerComponent 8` +
      ` /Interpolate true /DecodeParms << /Predictor 15 /Colors 3 /BitsPerComponent 8 /Columns ${width} >>`,
    new Blob(strips),
  );
}
