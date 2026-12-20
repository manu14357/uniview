import { firstPicture } from '../pages/layout';
import type { PageLink, PageSize, PageText, TextRun } from '../pages/types';
import { moving } from '../shared/engineServe';
import { PdfDocument } from './engine/pdf.js';
import type { PdfApi } from './protocol';
import { systemGlyph } from './systemGlyph';
import { WARM_UP_FILE } from './warmUpFile';

const documents = new Map<number, PdfDocument>();

function opened(id: number): PdfDocument {
  const document = documents.get(id);
  if (!document) throw new Error('[closed] The document was closed.');
  return document;
}

/** Ligatures and letter forms that fonts use, as the letters a reader would type. */
const FORMS = /[\uFB00-\uFB4F\uFB50-\uFDCF\uFDF0-\uFDFF\uFE70-\uFEFC]/g;

function readText(document: PdfDocument, page: number): PageText {
  const found = document.text(page);
  const texts = found.text().split('\0');
  const places = found.places();
  found.free();
  const runs: TextRun[] = [];
  for (let i = 0; i + 6 <= places.length; i += 6) {
    const run: TextRun = {
      text: texts[i / 6].replace(FORMS, (form) => form.normalize('NFKC')),
      x: places[i],
      y: places[i + 1],
      width: places[i + 2],
      height: places[i + 3],
    };
    if (places[i + 4]) run.angle = places[i + 4];
    if (places[i + 5]) run.rtl = true;
    runs.push(run);
  }
  return { runs };
}

function readLinks(document: PdfDocument, page: number): PageLink[] {
  const found = document.links(page);
  const addresses = found.addresses().split('\0');
  const places = found.places();
  found.free();
  const links: PageLink[] = [];
  for (let i = 0; i + 6 <= places.length; i += 6) {
    const [x, y, width, height, target, targetY] = places.subarray(i, i + 6);
    const url = addresses[i / 6];
    links.push({ x, y, width, height, ...(url ? { url } : { page: target, pageY: targetY }) });
  }
  return links;
}

function sizesOf(document: PdfDocument): PageSize[] {
  const sizes = document.sizes();
  return Array.from({ length: sizes.length / 2 }, (_, i) => ({ width: sizes[2 * i], height: sizes[2 * i + 1] }));
}

/** What the worker does for the page. */
export const pdfMethods: PdfApi = {
  open: (id, data, password) => {
    const document = new PdfDocument(new Uint8Array(data), password, systemGlyph);
    documents.get(id)?.free();
    documents.set(id, document);
    return { pages: sizesOf(document), title: document.title()?.trim() || undefined, author: document.author()?.trim() || undefined };
  },
  draw: (id, page, { scale, left, top }, width, height) => {
    const pixels = opened(id).draw(page, scale, left, top, width, height) as Uint8ClampedArray<ArrayBuffer>;
    return moving(pixels, [pixels.buffer]);
  },
  first: (id, index, view) => {
    const document = opened(id);
    const picture = firstPicture(sizesOf(document), index, view);
    if (!picture) return null;
    const { scale, width, height } = picture;
    const pixels = document.draw(index, scale, 0, 0, width, height) as Uint8ClampedArray<ArrayBuffer>;
    return moving({ index, scale, width, height, pixels }, [pixels.buffer]);
  },
  text: (id, page) => readText(opened(id), page),
  links: (id, page) => readLinks(opened(id), page),
  close: (id) => {
    documents.get(id)?.free();
    documents.delete(id);
  },
};

/** Draw and read the built-in file once; the first time as large as pages are, so that the memory for them is there. */
export function warmUp(run: number): void {
  const document = new PdfDocument(
    Uint8Array.from(atob(WARM_UP_FILE), (letter) => letter.charCodeAt(0)),
    '',
  );
  const [width, height] = document.sizes();
  const scale = run ? 0.75 : 1.5;
  document.draw(0, scale, 0, 0, Math.floor(width * scale), Math.floor(height * scale));
  document.text(0).free();
  document.free();
}
