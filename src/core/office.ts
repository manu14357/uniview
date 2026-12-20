import type { SupportedFormat } from './types';

/** The main part of each kind of document, as every Office program names it. */
const PARTS: [prefix: string, format: SupportedFormat][] = [
  ['ppt/presentation', 'pptx'],
  ['word/document', 'docx'],
  ['xl/workbook.bin', 'xlsb'],
  ['xl/workbook', 'xlsx'],
];

/** Names looked at before giving up: the main part is among the first ones. */
const MOST_ENTRIES = 5000;

/**
 * The kind of a zip-based Office file, from the names in the list at the end
 * of the zip. `null` for any other file, also for a damaged zip.
 */
export function officeFormat(data: ArrayBuffer): SupportedFormat | null {
  const view = new DataView(data);
  if (data.byteLength < 22 || view.getUint32(0) !== 0x504b0304) return null;
  let end = data.byteLength - 22;
  const first = Math.max(0, end - 0xffff); // a comment may follow
  while (end >= first && view.getUint32(end) !== 0x504b0506) end--;
  if (end < first) return null;
  let at = view.getUint32(end + 16, true);
  for (let i = 0; i < MOST_ENTRIES && at + 46 <= end && view.getUint32(at) === 0x504b0102; i++) {
    const length = view.getUint16(at + 28, true);
    const start = String.fromCharCode(...new Uint8Array(data, at + 46, Math.min(length, 24, end - at - 46)));
    const name = start.replaceAll('\\', '/').toLowerCase();
    const found = PARTS.find(([part]) => name.startsWith(part));
    if (found) return found[1];
    at += 46 + length + view.getUint16(at + 30, true) + view.getUint16(at + 32, true);
  }
  return null;
}
