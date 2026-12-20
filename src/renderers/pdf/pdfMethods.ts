import type { PageLink, PageText, TextRun } from '../pages/types';
import { moving } from '../shared/engineServe';
import { PdfDocument } from './engine/pdf.js';
import type { PdfApi } from './protocol';
import { systemGlyph } from './systemGlyph';
import { warmUpPdf } from './warmUp';

const documents = new Map<number, PdfDocument>();
let nextId = 1;

function opened(id: number): PdfDocument {
  const document = documents.get(id);
  if (!document) throw new Error('The document was closed.');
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

/** What the worker does for the page. */
export const pdfMethods: PdfApi = {
  open: (data, password) => {
    const document = new PdfDocument(new Uint8Array(data), password, systemGlyph);
    const id = nextId++;
    documents.set(id, document);
    const sizes = document.sizes();
    const pages = Array.from({ length: sizes.length / 2 }, (_, i) => ({ width: sizes[2 * i], height: sizes[2 * i + 1] }));
    return { id, pages, title: document.title()?.trim() || undefined, author: document.author()?.trim() || undefined };
  },
  draw: (id, page, { scale, left, top }, width, height) => {
    const pixels = opened(id).draw(page, scale, left, top, width, height) as Uint8ClampedArray<ArrayBuffer>;
    return moving(pixels, [pixels.buffer]);
  },
  text: (id, page) => readText(opened(id), page),
  links: (id, page) => readLinks(opened(id), page),
  close: (id) => {
    documents.get(id)?.free();
    documents.delete(id);
  },
};

/** Draw and read the built-in file once. */
export function warmUp(): void {
  const document = new PdfDocument(warmUpPdf(), '');
  document.draw(0, 1.5, 0, 0, 300, 300);
  document.text(0).free();
  document.free();
}
