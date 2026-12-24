/** Give the graphics card a picture that the worker decoded, with smaller copies for a sheet seen from afar. */
export function pictureTexture(gl: WebGL2RenderingContext, image: ImageBitmap): WebGLTexture {
  const texture = gl.createTexture()!;
  gl.bindTexture(gl.TEXTURE_2D, texture);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, fitting(image, gl.getParameter(gl.MAX_TEXTURE_SIZE) as number));
  gl.generateMipmap(gl.TEXTURE_2D);
  return texture;
}

/** The picture, smaller if it has more pixels in a row than the graphics card takes. */
function fitting(image: ImageBitmap, most: number): ImageBitmap | ImageData {
  const shrink = most / Math.max(image.width, image.height);
  if (shrink >= 1) return image;
  const [width, height] = [image.width, image.height].map((side) => Math.max(1, Math.floor(side * shrink)));
  const ctx = new OffscreenCanvas(width, height).getContext('2d')!;
  ctx.drawImage(image, 0, 0, width, height);
  const pixels = ctx.getImageData(0, 0, width, height);
  // As the pictures of the worker are.
  for (let i = 0; i < pixels.data.length; i++) if (i % 4 < 3) pixels.data[i] *= pixels.data[i - (i % 4) + 3] / 255;
  return pixels;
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
