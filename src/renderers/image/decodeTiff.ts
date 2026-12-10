/** Largest TIFF page decoded, in pixels; bigger pages would exhaust memory. */
const MAX_PIXELS = 80_000_000;

/** Decode every page of a TIFF file into PNG blobs. */
export async function decodeTiff(data: ArrayBuffer): Promise<Blob[]> {
  const UTIF = await import('utif');
  const ifds = UTIF.decode(data).filter((ifd) => ifd.width > 0 && ifd.height > 0);
  if (ifds.length === 0) throw new Error('The TIFF file has no readable pages.');
  const pages: Blob[] = [];
  for (const ifd of ifds) {
    if (ifd.width * ifd.height > MAX_PIXELS) throw new Error('This TIFF page is too large to display.');
    UTIF.decodeImage(data, ifd);
    const rgba = UTIF.toRGBA8(ifd);
    const canvas = document.createElement('canvas');
    canvas.width = ifd.width;
    canvas.height = ifd.height;
    const context = canvas.getContext('2d');
    if (!context) throw new Error('Canvas is not available.');
    context.putImageData(new ImageData(new Uint8ClampedArray(rgba.buffer as ArrayBuffer, rgba.byteOffset, rgba.byteLength), ifd.width, ifd.height), 0, 0);
    pages.push(
      await new Promise<Blob>((resolve, reject) =>
        canvas.toBlob((blob) => (blob ? resolve(blob) : reject(new Error('The TIFF page could not be converted.'))), 'image/png'),
      ),
    );
    canvas.width = 0;
    canvas.height = 0;
  }
  return pages;
}
