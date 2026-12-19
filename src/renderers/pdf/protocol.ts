import type { DrawArea, PageLink, PageSize, PageText } from '../pages/types';

/** A document that the engine has open. */
export interface OpenedPdf {
  /** Its number in the engine. */
  id: number;
  pages: PageSize[];
  title?: string;
  author?: string;
}

/** What the worker answers; see pdf.worker.ts. */
export type PdfApi = {
  open: (data: ArrayBuffer, password: string) => OpenedPdf;
  /** RGBA pixels of a part of a page, `width * height * 4` bytes. */
  draw: (id: number, page: number, area: DrawArea, width: number, height: number) => Uint8ClampedArray<ArrayBuffer>;
  text: (id: number, page: number) => PageText;
  links: (id: number, page: number) => PageLink[];
  close: (id: number) => void;
};
