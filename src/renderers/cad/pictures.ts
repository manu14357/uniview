import type { LabelView } from './labels';
import type { CadPicture } from './protocol';

/** Draw the pictures of a sheet onto a 2D canvas. */
export function drawPictures(ctx: CanvasRenderingContext2D, pictures: readonly CadPicture[], view: LabelView): void {
  const { centerX, centerY, scale, width, height } = view;
  ctx.save();
  ctx.setTransform(scale, 0, 0, scale, width / 2 - centerX * scale, height / 2 + centerY * scale);
  ctx.imageSmoothingQuality = 'high';
  for (const { box, image } of pictures) {
    if (image) ctx.drawImage(image, box[0], -box[3], box[2] - box[0], box[3] - box[1]);
  }
  ctx.restore();
}

/** A picture on a canvas of its own, on white paper. */
export function pictureCanvas(image: ImageBitmap): HTMLCanvasElement {
  const canvas = document.createElement('canvas');
  canvas.width = image.width;
  canvas.height = image.height;
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error('This browser cannot draw the pictures of the drawing.');
  ctx.fillStyle = '#ffffff';
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.drawImage(image, 0, 0);
  return canvas;
}
