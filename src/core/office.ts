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

/** The same for the files of Office 97 to 2003. */
const STREAMS: Record<string, SupportedFormat> = {
  'PowerPoint Document': 'ppt',
  PP97_DUALSTORAGE: 'ppt',
  PP40: 'ppt',
  Workbook: 'xls',
  Book: 'xls',
  WordDocument: 'doc',
};

/** The kind of an Office file by what is in it. `null` for any other file, also for a damaged one. */
export function officeFormat(data: ArrayBuffer): SupportedFormat | null {
  if (data.byteLength < 22) return null;
  const view = new DataView(data);
  const signature = view.getUint32(0);
  if (signature === 0x504b0304) return fromZip(view);
  return signature === 0xd0cf11e0 && data.byteLength >= 512 ? fromCompound(view) : null;
}

/** From the list of names at the start of the tree, which is one or a few sectors. */
function fromCompound(view: DataView): SupportedFormat | null {
  const shift = view.getUint16(30, true);
  if (shift !== 9 && shift !== 12) return null;
  const size = 2 ** shift;
  const place = (sector: number) => (sector + 1) * size;
  const number = (at: number) => (at + 4 <= view.byteLength ? view.getUint32(at, true) : 0xffffffff);
  let sector = number(48);
  for (let i = 0; i < MOST_ENTRIES && place(sector) + size <= view.byteLength; i++) {
    for (let at = place(sector); at < place(sector) + size; at += 128) {
      const length = Math.min(32, view.getUint16(at + 64, true) / 2 - 1);
      const letters = Array.from({ length: Math.max(0, length) }, (_, k) => view.getUint16(at + k * 2, true));
      const name = String.fromCharCode(...letters);
      if (Object.hasOwn(STREAMS, name)) return STREAMS[name];
    }
    // The table of sectors says where the list goes on. Its own sectors are
    // listed in the head of the file, which is enough for files up to 7 MB.
    const table = Math.floor(sector / (size / 4));
    if (table >= 109) return null;
    sector = number(place(number(76 + table * 4)) + (sector % (size / 4)) * 4);
  }
  return null;
}

/** From the names in the list at the end of the zip. */
function fromZip(view: DataView): SupportedFormat | null {
  const data = view.buffer as ArrayBuffer;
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
