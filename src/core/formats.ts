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
  pptx: 'slides',
  ppsx: 'slides',
  pptm: 'slides',
  potx: 'slides',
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
  'application/vnd.openxmlformats-officedocument.presentationml.presentation': 'pptx',
  'application/vnd.openxmlformats-officedocument.presentationml.slideshow': 'ppsx',
  'application/vnd.openxmlformats-officedocument.presentationml.template': 'potx',
  'application/vnd.ms-powerpoint.presentation.macroenabled.12': 'pptm',
  'application/vnd.ms-powerpoint.slideshow.macroenabled.12': 'ppsx',
  'application/vnd.ms-powerpoint.template.macroenabled.12': 'potx',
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
  doc: 'Legacy Word 97-2003 (.doc) files cannot be displayed. Save the file as .docx.',
  ppt: 'Legacy PowerPoint 97-2003 (.ppt) files cannot be displayed yet. Save the file as .pptx.',
  pps: 'Legacy PowerPoint 97-2003 (.pps) files cannot be displayed yet. Save the file as .ppsx.',
  slddrw: 'SolidWorks drawings (.slddrw) cannot be displayed. Export the drawing as PDF or DWG.',
  idw: 'Inventor drawings (.idw) cannot be displayed. Export the drawing as PDF or DWG.',
};

export function formatFamily(format: SupportedFormat): FormatFamily {
  return FAMILY[format];
}

export function isSupportedFormat(value: string): value is SupportedFormat {
  return value in FAMILY;
}

/** Lower-case extension of a file name or URL path, without the dot. */
export function extensionOf(name: string): string {
  const path = name.split(/[?#]/)[0];
  // Creo adds a version number: `cover.prt.12`.
  const base = path.slice(path.lastIndexOf('/') + 1).replace(/(\.(?:prt|asm))\.\d+$/i, '$1');
  const dot = base.lastIndexOf('.');
  return dot > 0 || (dot === 0 && base.length > 1) ? base.slice(dot + 1).toLowerCase() : '';
}

export function formatFromName(name: string): SupportedFormat | null {
  return EXTENSIONS[extensionOf(name)] ?? null;
}

export function formatFromMime(mime: string | null | undefined): SupportedFormat | null {
  if (!mime) return null;
  return MIME[mime.split(';')[0].trim().toLowerCase()] ?? null;
}

/** The format a source most likely has, judged before any of it is read. */
export function expectedFormat(source: FileSource, fileName?: string): SupportedFormat | null {
  if (fileName !== undefined) return formatFromName(fileName);
  if (typeof source === 'string') return formatFromName(source);
  if (!(source instanceof Blob)) return source instanceof ArrayBuffer ? formatFromBytes(source) : null;
  return (source instanceof File ? formatFromName(source.name) : null) ?? formatFromMime(source.type);
}

/** Reason a known but unrenderable format is refused, or `null`. */
export function unsupportedReason(name: string): string | null {
  return UNSUPPORTED[extensionOf(name)] ?? null;
}

function startsWith(bytes: Uint8Array, signature: number[], offset = 0): boolean {
  if (bytes.length < offset + signature.length) return false;
  return signature.every((value, i) => bytes[offset + i] === value);
}

/** Outlook's `winmail.dat`. */
const TNEF = [0x78, 0x9f, 0x3e, 0x22];

/**
 * Detect a format from the first bytes of a file. Used when the name and MIME
 * type are missing or generic.
 */
export function formatFromBytes(data: ArrayBuffer): SupportedFormat | null {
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
  const office = officeFormat(data);
  if (office) return office;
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
  return null;
}

/** Extensions to offer in a file picker's `accept` attribute. */
export const ACCEPTED_EXTENSIONS: readonly string[] = Object.keys(EXTENSIONS).map((ext) => `.${ext}`);

/** Families whose files are all zip files, and are easily given each other's endings. */
const OFFICE = new Set<FormatFamily>(['word', 'spreadsheet', 'slides']);

export interface DetectInput {
  name: string;
  mime?: string | null;
  data: ArrayBuffer;
  explicit?: SupportedFormat;
}

/**
 * Pick the format for a loaded file. Order: explicit prop, extension, MIME
 * type, then content sniffing. The extension wins over the MIME type because
 * browsers report generic or wrong types for CAD and CSV files (Windows labels
 * `.csv` as `application/vnd.ms-excel`).
 */
export function detectFormat({ name, mime, data, explicit }: DetectInput): SupportedFormat | null {
  if (explicit) return explicit;
  if (startsWith(new Uint8Array(data), TNEF)) return 'msg'; // named .dat, like many a text file
  const named = formatFromName(name) ?? formatFromMime(mime);
  if (!named) return formatFromBytes(data);
  // A document with the ending of another kind of document.
  const office = OFFICE.has(formatFamily(named)) ? officeFormat(data) : null;
  return office && formatFamily(office) !== formatFamily(named) ? office : named;
}
