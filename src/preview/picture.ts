/** A picture as browsers show it. */
export interface Picture {
  data: Uint8Array;
  type: 'image/png' | 'image/jpeg' | 'image/bmp';
  width: number;
  height: number;
}

const PNG = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
const JPEG = [0xff, 0xd8, 0xff];
const BMP_HEADER = 14;
const LARGEST_SIDE = 16384;

export const viewOf = (data: Uint8Array) => new DataView(data.buffer, data.byteOffset, data.byteLength);

export function startsWith(data: Uint8Array, start: ArrayLike<number>, at = 0): boolean {
  for (let i = 0; i < start.length; i++) if (data[at + i] !== start[i]) return false;
  return true;
}

function picture(data: Uint8Array, type: Picture['type'], width: number, height: number): Picture | null {
  const fits = (side: number) => side >= 1 && side <= LARGEST_SIDE;
  return fits(width) && fits(height) ? { data, type, width, height } : null;
}

function png(data: Uint8Array): Picture | null {
  if (data.length < 33) return null;
  const view = viewOf(data);
  return picture(data, 'image/png', view.getUint32(16), view.getUint32(20));
}

function jpeg(data: Uint8Array): Picture | null {
  const view = viewOf(data);
  for (let at = 2; at + 9 <= data.length && data[at] === 0xff; ) {
    const marker = data[at + 1];
    const isSize = marker >= 0xc0 && marker <= 0xcf && marker !== 0xc4 && marker !== 0xc8 && marker !== 0xcc;
    if (isSize) return picture(data, 'image/jpeg', view.getUint16(at + 7), view.getUint16(at + 5));
    if (marker === 0xda) return null;
    at += 2 + view.getUint16(at + 2);
  }
  return null;
}

/** A Windows bitmap as programs keep it in memory, without the header of a file. */
export function bitmap(data: Uint8Array): Picture | null {
  if (data.length < 40) return null;
  const view = viewOf(data);
  const header = view.getUint32(0, true);
  const [width, height] = [view.getInt32(4, true), Math.abs(view.getInt32(8, true))];
  const [planes, bits, packing] = [view.getUint16(12, true), view.getUint16(14, true), view.getUint32(16, true)];
  if (![40, 108, 124].includes(header) || planes !== 1 || ![1, 4, 8, 16, 24, 32].includes(bits) || packing > 3) return null;
  const masks = packing === 3 && header === 40 ? 12 : 0;
  const colors = view.getUint32(32, true) || (bits <= 8 ? 1 << bits : 0);
  if (colors > 256) return null;
  const file = new Uint8Array(BMP_HEADER + data.length);
  const start = viewOf(file);
  file.set([0x42, 0x4d]);
  start.setUint32(2, file.length, true);
  start.setUint32(10, BMP_HEADER + header + masks + 4 * colors, true);
  file.set(data, BMP_HEADER);
  return picture(file, 'image/bmp', width, height);
}

export function pictureOf(data: Uint8Array): Picture | null {
  if (startsWith(data, PNG)) return png(data);
  if (startsWith(data, JPEG)) return jpeg(data);
  return bitmap(data);
}

/** The first picture that starts in the first `most` bytes, after what a program writes in front of it. */
export function pictureIn(data: Uint8Array, most = 4096): Picture | null {
  const end = Math.min(most, data.length - 40);
  for (let at = 0; at < end; at++) {
    const byte = data[at];
    if (byte !== PNG[0] && byte !== JPEG[0] && byte !== 40) continue;
    const found = pictureOf(data.subarray(at));
    if (found) return found;
  }
  return null;
}

/** So much two parts of one colour may differ after packing as a JPEG, of 255. */
const SAME = 8;

function canvasOf(width: number, height: number) {
  if (typeof OffscreenCanvas !== 'undefined') return new OffscreenCanvas(width, height);
  return Object.assign(document.createElement('canvas'), { width, height });
}

/** Large enough that few pictures need a closer look. */
const SMALL_SIDE = 64;

/** Whether all of a picture has one colour when it is drawn in this size. */
function hasOneColor(image: ImageBitmap, width: number, height: number): boolean {
  const context = canvasOf(width, height).getContext('2d', { willReadFrequently: true }) as
    | CanvasRenderingContext2D
    | OffscreenCanvasRenderingContext2D
    | null;
  if (!context) return false;
  context.fillStyle = '#fff';
  context.fillRect(0, 0, width, height);
  context.drawImage(image, 0, 0, width, height);
  const { data } = context.getImageData(0, 0, width, height);
  for (let i = 4; i < data.length; i++) if (Math.abs(data[i] - data[i & 3]) > SAME) return false;
  return true;
}

/** Whether there is nothing on a picture: programs often save a white one. */
export function isBlank(image: ImageBitmap): boolean {
  const { width, height } = image;
  // Thin lines can be lost in the small one, but no colour can be added.
  return hasOneColor(image, Math.min(width, SMALL_SIDE), Math.min(height, SMALL_SIDE)) && hasOneColor(image, width, height);
}
