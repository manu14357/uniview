export interface TiffPageInfo {
  /** Pixels, after turning the page as its file says. */
  width: number;
  height: number;
  /** Width of a pixel by its height; faxes have narrow ones. */
  aspect: number;
  /** Pixels per inch. */
  resolution?: number;
}

export interface TiffInfo {
  title: string;
  author: string;
  pages: TiffPageInfo[];
}

/** A piece of a page, in pixels of the page. */
export interface Area {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface TiffPicture {
  area: Area;
  /** Every pixel of the picture stands for this many of the page in each direction. */
  shrink: number;
  width: number;
  height: number;
  rgba: Uint8ClampedArray<ArrayBuffer>;
  /** A part of it could not be read, and is missing. */
  damaged: boolean;
}

/** What the TIFF worker answers. The page numbers the files it opens. */
export type TiffApi = {
  /** Opens a file and draws its first page, with at most `pixels` pixels. */
  open: (file: number, data: ArrayBuffer | Blob, pixels: number) => { info: TiffInfo; picture: TiffPicture };
  draw: (file: number, page: number, area: Area, shrink: number) => TiffPicture;
  close: (file: number) => void;
};

/** How much smaller a page has to be drawn to have at most `pixels` pixels: 1, 2, 4 and so on. */
export function shrinkFor({ width, height }: { width: number; height: number }, pixels: number): number {
  let shrink = 1;
  while (shrink < 128 && Math.ceil(width / shrink) * Math.ceil(height / shrink) > pixels) shrink *= 2;
  return shrink;
}
