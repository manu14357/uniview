import { nameFromUrl } from './loadSource';
import { MODEL_FORMATS } from '../renderers/model/formats';
import { officeFormat } from './office';
import type { FileSource, FormatFamily, SupportedFormat } from './types';

const FAMILY: Record<SupportedFormat, FormatFamily> = {
  dwg: 'cad',
  dxf: 'cad',
  step: 'model',
  glb: 'model',
  gltf: 'model',
  jt: 'model',
  iges: 'model',
  sldprt: 'model',
  sldasm: 'model',
  ipt: 'model',
  iam: 'model',
  prt: 'model',
  catpart: 'model',
  catproduct: 'model',
  cgr: 'model',
  f3d: 'model',
  fcstd: 'model',
  '3dm': 'model',
  par: 'model',
  psm: 'model',
  asm: 'model',
  eprt: 'model',
  easm: 'model',
  'onshape-bundle': 'model',
  usd: 'model',
  usdz: 'model',
  x_t: 'model',
  x_b: 'model',
  sat: 'model',
  sab: 'model',
  pdf: 'pdf',
  docx: 'word',
  docm: 'word',
  dotx: 'word',
  dotm: 'word',
  doc: 'word',
  pptx: 'slides',
  ppsx: 'slides',
  pptm: 'slides',
  potx: 'slides',
  ppt: 'slides',
  pps: 'slides',
  xlsx: 'spreadsheet',
  xlsm: 'spreadsheet',
  xlsb: 'spreadsheet',
  xls: 'spreadsheet',
  ods: 'spreadsheet',
  csv: 'spreadsheet',
  tsv: 'spreadsheet',
  png: 'image',
  jpg: 'image',
  jpeg: 'image',
  gif: 'image',
  webp: 'image',
  bmp: 'image',
  avif: 'image',
  ico: 'image',
  svg: 'image',
  tiff: 'image',
  eml: 'email',
  msg: 'email',
  html: 'html',
  txt: 'text',
  log: 'text',
  md: 'text',
  json: 'text',
  xml: 'text',
  config: 'text',
  ini: 'text',
  yaml: 'text',
  dat: 'text',
  rtf: 'text',
};

const MODEL_EXTENSIONS = Object.fromEntries(
  MODEL_FORMATS.flatMap(({ extensions }) =>
    Object.entries(extensions).flatMap(([format, names]) => names.map((name) => [name, format])),
  ),
) as Record<string, SupportedFormat>;

/** File extensions (lower case, no dot) mapped to formats. */
const EXTENSIONS: Record<string, SupportedFormat> = {
  ...(Object.fromEntries(Object.keys(FAMILY).map((f) => [f, f])) as Record<string, SupportedFormat>),
  // Templates and standards of AutoCAD are drawings under another name.
  dwt: 'dwg',
  dws: 'dwg',
  tif: 'tiff',
  apng: 'png',
  jfif: 'jpg',
  jpe: 'jpg',
  dib: 'bmp',
  cur: 'ico',
  htm: 'html',
  xhtml: 'html',
  text: 'txt',
  cfg: 'config',
  conf: 'config',
  yml: 'yaml',
  markdown: 'md',
  dot: 'doc',
  ppsm: 'ppsx',
  potm: 'potx',
  mbox: 'eml',
  emlx: 'eml',
  mht: 'eml',
  mhtml: 'eml',
  oft: 'msg',
  tnef: 'msg',
  ...MODEL_EXTENSIONS,
};

const MIME: Record<string, SupportedFormat> = {
  'application/pdf': 'pdf',
  'application/vnd.openxmlformats-officedocument.wordprocessingml.document': 'docx',
  'application/vnd.openxmlformats-officedocument.wordprocessingml.template': 'dotx',
  'application/vnd.ms-word.document.macroenabled.12': 'docm',
  'application/vnd.ms-word.template.macroenabled.12': 'dotm',
  'application/msword': 'doc',
  'application/vnd.openxmlformats-officedocument.presentationml.presentation': 'pptx',
  'application/vnd.openxmlformats-officedocument.presentationml.slideshow': 'ppsx',
  'application/vnd.openxmlformats-officedocument.presentationml.template': 'potx',
  'application/vnd.ms-powerpoint.presentation.macroenabled.12': 'pptm',
  'application/vnd.ms-powerpoint.slideshow.macroenabled.12': 'ppsx',
  'application/vnd.ms-powerpoint.template.macroenabled.12': 'potx',
  'application/vnd.ms-powerpoint': 'ppt',
  'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet': 'xlsx',
  'application/vnd.ms-excel.sheet.macroenabled.12': 'xlsm',
  'application/vnd.ms-excel.sheet.binary.macroenabled.12': 'xlsb',
  'application/vnd.ms-excel': 'xls',
  'application/vnd.oasis.opendocument.spreadsheet': 'ods',
  'text/csv': 'csv',
  'text/tab-separated-values': 'tsv',
  'image/vnd.dxf': 'dxf',
  'application/dxf': 'dxf',
  'image/vnd.dwg': 'dwg',
  'image/x-dwg': 'dwg',
  'application/acad': 'dwg',
  'image/png': 'png',
  'image/jpeg': 'jpg',
  'image/gif': 'gif',
  'image/webp': 'webp',
  'image/bmp': 'bmp',
  'image/x-ms-bmp': 'bmp',
  'image/apng': 'png',
  'image/avif': 'avif',
  'image/x-icon': 'ico',
  'image/vnd.microsoft.icon': 'ico',
  'image/svg+xml': 'svg',
  'image/tiff': 'tiff',
  'message/rfc822': 'eml',
  'application/mbox': 'eml',
  'multipart/related': 'eml',
  'application/vnd.ms-outlook': 'msg',
  'application/ms-tnef': 'msg',
  'application/vnd.ms-tnef': 'msg',
  'text/html': 'html',
  'application/xhtml+xml': 'html',
  'text/plain': 'txt',
  'text/markdown': 'md',
  'application/json': 'json',
  'application/xml': 'xml',
  'text/xml': 'xml',
  'application/rtf': 'rtf',
  'text/rtf': 'rtf',
  ...Object.assign({}, ...MODEL_FORMATS.map((m) => m.mime)),
};

/** Known formats UniView deliberately does not render, with a reason. */
const UNSUPPORTED: Record<string, string> = {
  heic: 'HEIC photos cannot be displayed. Save the photo as JPEG.',
  heif: 'HEIC photos cannot be displayed. Save the photo as JPEG.',
  slddrw: 'SolidWorks drawings (.slddrw) cannot be displayed. Export the drawing as PDF or DWG.',
  idw: 'Inventor drawings (.idw) cannot be displayed. Export the drawing as PDF or DWG.',
};

export function formatFamily(format: SupportedFormat): FormatFamily {
  return FAMILY[format];
}

export function isSupportedFormat(value: string): value is SupportedFormat {
  return Object.hasOwn(FAMILY, value);
}

/** Look up what a file says of itself, which can be any word, also `constructor`. */
function find<T>(table: Record<string, T>, key: string): T | null {
  return Object.hasOwn(table, key) ? table[key] : null;
}

/** A format by any of its names, such as `tif` for `tiff`. */
export function formatNamed(name: string): SupportedFormat | null {
  return find(EXTENSIONS, name.toLowerCase().replace(/^\./, ''));
}

/** Lower-case extension of a file name or URL path, without the dot. */
export function extensionOf(name: string): string {
  // "#" and "?" end the path of a URL, but files are called "Part #3.step" as well.
  const whole = endingOf(name);
  return find(EXTENSIONS, whole) || find(UNSUPPORTED, whole) ? whole : endingOf(name.split(/[?#]/)[0]);
}

function endingOf(path: string): string {
  // Creo adds a version number: `cover.prt.12`.
  const base = path.slice(path.lastIndexOf('/') + 1).trimEnd().replace(/(\.(?:prt|asm))\.\d+$/i, '$1');
  const dot = base.lastIndexOf('.');
  return dot > 0 || (dot === 0 && base.length > 1) ? base.slice(dot + 1).toLowerCase() : '';
}

export function formatFromName(name: string): SupportedFormat | null {
  return find(EXTENSIONS, extensionOf(name));
}

export function formatFromMime(mime: string | null | undefined): SupportedFormat | null {
  if (!mime) return null;
  return find(MIME, mime.split(/[;,]/)[0].trim().toLowerCase());
}

/** The format a source most likely has, judged before any of it is read. */
export function expectedFormat(source: FileSource, fileName?: string): SupportedFormat | null {
  if (fileName !== undefined) return formatFromName(fileName);
  if (typeof source === 'string') {
    return /^data:/i.test(source) ? formatFromMime(source.slice(5, 200)) : formatFromName(nameFromUrl(source));
  }
  if (!(source instanceof Blob)) return source instanceof ArrayBuffer ? formatFromBytes(source) : null;
  return (source instanceof File ? formatFromName(source.name) : null) ?? formatFromMime(source.type);
}

/** Reason a known but unrenderable format is refused, or `null`. */
export function unsupportedReason(name: string): string | null {
  return find(UNSUPPORTED, extensionOf(name));
}

function startsWith(bytes: Uint8Array, signature: number[], offset = 0): boolean {
  if (bytes.length < offset + signature.length) return false;
  return signature.every((value, i) => bytes[offset + i] === value);
}

/** Outlook's `winmail.dat`. */
const TNEF = [0x78, 0x9f, 0x3e, 0x22];

/** A format whose first bytes leave no doubt about it. */
function formatFromSignature(data: ArrayBuffer): SupportedFormat | null {
  const bytes = new Uint8Array(data, 0, Math.min(data.byteLength, 512));
  const ascii = String.fromCharCode(...bytes.subarray(0, 64));
  if (ascii.startsWith('%PDF-')) return 'pdf';
  if (/^AC10\d\d/.test(ascii)) return 'dwg';
  if (ascii.startsWith('AutoCAD Binary DXF')) return 'dxf';
  if (startsWith(bytes, [0x89, 0x50, 0x4e, 0x47])) return 'png';
  if (startsWith(bytes, [0xff, 0xd8, 0xff])) return 'jpg';
  if (ascii.startsWith('GIF8')) return 'gif';
  if (ascii.startsWith('RIFF') && ascii.slice(8, 12) === 'WEBP') return 'webp';
  // BMP: "BM" plus the file size stored in the header, to avoid matching text.
  if (ascii.startsWith('BM') && data.byteLength >= 6) {
    if (new DataView(data).getUint32(2, true) === data.byteLength) return 'bmp';
  }
  // The second pair is BigTIFF, for files over 4 GB.
  if (/^(II[*+]\0|MM\0[*+])/.test(ascii)) return 'tiff';
  if (/^.{4}ftypavi[fs]/s.test(ascii)) return 'avif';
  if (startsWith(bytes, [0, 0, 1, 0]) && bytes[4] > 0 && bytes[5] === 0 && bytes[9] === 0) return 'ico';
  if (ascii.startsWith('{\\rtf')) return 'rtf';
  if (startsWith(bytes, TNEF)) return 'msg';
  return officeFormat(data);
}

/**
 * Detect a format from the first bytes of a file. Used when the name and MIME
 * type are missing or generic.
 */
export function formatFromBytes(data: ArrayBuffer): SupportedFormat | null {
  const certain = formatFromSignature(data);
  if (certain) return certain;
  const bytes = new Uint8Array(data, 0, Math.min(data.byteLength, 512));
  const ascii = String.fromCharCode(...bytes.subarray(0, 64));
  for (const model of MODEL_FORMATS) {
    const found = model.detect?.(bytes, ascii);
    if (found) return found;
  }
  const text = new TextDecoder('utf-8', { fatal: false }).decode(bytes).trimStart();
  if (/^0\s*\r?\n\s*SECTION/.test(text) || /^999\s*\r?\n/.test(text)) return 'dxf';
  if (/^<svg[\s>]/i.test(text) || (/^<\?xml/i.test(text) && /<svg[\s>]/i.test(text))) return 'svg';
  if (/^<!doctype html|^<html[\s>]/i.test(text)) return 'html';
  if (/^<\?xml/i.test(text)) return 'xml';
  if (/^(Return-Path|Received|From|MIME-Version|Message-ID|Date|Subject):/im.test(text.slice(0, 200))) {
    return 'eml';
  }
  if (/^From \S.*\d{4}\r?\n[\w-]+:/.test(text)) return 'eml'; // a mailbox
  return null;
}

/** Extensions to offer in a file picker's `accept` attribute. */
export const ACCEPTED_EXTENSIONS: readonly string[] = Object.keys(EXTENSIONS).map((ext) => `.${ext}`);

/**
 * The `types` of `showOpenFilePicker`, so that it lists the files UniView opens.
 * Browsers refuse an extension with `_` or `-` there, so Parasolid's `.x_t` and
 * `.x_b` are found under "All files", which the file window offers as well.
 */
export const FILE_PICKER_TYPES: { description: string; accept: Record<string, string[]> }[] = [
  {
    description: 'Files that can be previewed',
    // A type of our own: the browser adds the extensions it knows for a real one.
    accept: { 'application/x-uniview': ACCEPTED_EXTENSIONS.filter((ext) => /^\.[a-z0-9]{1,15}$/.test(ext)) },
  },
];

export interface DetectInput {
  name: string;
  mime?: string | null;
  data: ArrayBuffer;
  explicit?: SupportedFormat;
}

/** Letters only at the start, as no file of Word has them; not for empty files. */
function isPlainText(data: ArrayBuffer): boolean {
  const start = new Uint8Array(data, 0, Math.min(data.byteLength, 512));
  const isText = (byte: number) => byte >= 32 || (byte >= 9 && byte <= 13);
  return start.length > 0 && start.every(isText) && !startsWith(start, [0x50, 0x4b]);
}

/**
 * Pick the format for a loaded file. Order: explicit prop, extension, MIME
 * type, then content sniffing. The extension wins over the MIME type because
 * browsers report generic or wrong types for CAD and CSV files (Windows labels
 * `.csv` as `application/vnd.ms-excel`). A file whose first bytes are surely
 * those of another kind, such as a photo called `scan.pdf`, is what they say.
 * So is a web page called `.doc`: wikis and web programs export those for Word,
 * on their own or packed like a mail. And a `.doc` of plain text is shown as text.
 */
export function detectFormat({ name, mime, data, explicit }: DetectInput): SupportedFormat | null {
  if (explicit) return explicit;
  const certain = formatFromSignature(data);
  const reason = unsupportedReason(name);
  if (reason) return certain; // often a photo that a program saved as another kind than its name says
  const named = formatFromName(name) ?? formatFromMime(mime);
  if (!named) return certain ?? formatFromBytes(data);
  const family = formatFamily(named);
  if (!certain && family === 'word') {
    const inside = formatFromBytes(data);
    if (inside === 'html' || inside === 'eml') return inside;
    return named === 'doc' && isPlainText(data) ? 'txt' : named;
  }
  // Parts and drawings are told apart by their engines.
  if (!certain || family === 'cad' || family === 'model') return named;
  return formatFamily(certain) === family ? named : certain;
}
