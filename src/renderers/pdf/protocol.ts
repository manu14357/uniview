import type { DrawArea, PageLink, PageSize, PageText } from '../pages/types';

/** What the engine says about a document that it opened. */
export interface OpenedPdf {
  pages: PageSize[];
  title?: string;
  author?: string;
}

/** What the worker answers; see pdf.worker.ts. The page numbers the documents it opens. */
export type PdfApi = {
  open: (id: number, data: ArrayBuffer, password: string) => OpenedPdf;
  /** RGBA pixels of a part of a page, `width * height * 4` bytes. */
  draw: (id: number, page: number, area: DrawArea, width: number, height: number) => Uint8ClampedArray<ArrayBuffer>;
  text: (id: number, page: number) => PageText;
  links: (id: number, page: number) => PageLink[];
  close: (id: number) => void;
};
