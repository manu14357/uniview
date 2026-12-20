import { describe, expect, it } from 'vitest';
import {
  ACCEPTED_EXTENSIONS,
  detectFormat,
  expectedFormat,
  extensionOf,
  formatFamily,
  formatFromBytes,
  formatFromMime,
  formatFromName,
  unsupportedReason,
} from '../../src/core/formats';
import { engineFor } from '../../src/renderers/model/formats';

const bytes = (text: string) => new TextEncoder().encode(text).buffer as ArrayBuffer;
const raw = (...values: number[]) => new Uint8Array(values).buffer;

describe('extensionOf', () => {
  it('reads the extension of names and URLs', () => {
    expect(extensionOf('Plan.DWG')).toBe('dwg');
    expect(extensionOf('https://example.com/files/report.final.pdf?x=1#page=2')).toBe('pdf');
    expect(extensionOf('README')).toBe('');
    expect(extensionOf('cover.prt.12')).toBe('prt');
    expect(extensionOf('notes.txt.12')).toBe('12');
    expect(extensionOf('.env')).toBe('env');
  });
});

describe('formatFromName and formatFromMime', () => {
  it('maps extensions, including aliases', () => {
    expect(formatFromName('a.tif')).toBe('tiff');
    expect(formatFromName('a.htm')).toBe('html');
    expect(formatFromName('a.yml')).toBe('yaml');
    expect(formatFromName('a.xyz')).toBeNull();
  });

  it('maps MIME types and ignores parameters', () => {
    expect(formatFromMime('application/pdf')).toBe('pdf');
    expect(formatFromMime('text/csv; charset=utf-8')).toBe('csv');
    expect(formatFromMime(undefined)).toBeNull();
  });
});

describe('formatFromBytes', () => {
  it('recognises binary signatures', () => {
    expect(formatFromBytes(bytes('%PDF-1.7\n'))).toBe('pdf');
    expect(formatFromBytes(bytes('AC1032\0\0\0'))).toBe('dwg');
    expect(formatFromBytes(raw(0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a))).toBe('png');
    expect(formatFromBytes(raw(0xff, 0xd8, 0xff, 0xe0))).toBe('jpg');
    expect(formatFromBytes(bytes('GIF89a'))).toBe('gif');
    expect(formatFromBytes(raw(0x49, 0x49, 0x2a, 0x00))).toBe('tiff');
  });

  it('only treats "BM" as a bitmap when the stored size matches', () => {
    const bmp = new Uint8Array(54);
    bmp.set([0x42, 0x4d]);
    new DataView(bmp.buffer).setUint32(2, 54, true);
    expect(formatFromBytes(bmp.buffer)).toBe('bmp');
    expect(formatFromBytes(bytes('BMW parts list'))).toBeNull();
  });

  it('recognises text formats', () => {
    expect(formatFromBytes(bytes('  0\nSECTION\n  2\nHEADER'))).toBe('dxf');
    expect(formatFromBytes(bytes('<svg xmlns="http://www.w3.org/2000/svg"></svg>'))).toBe('svg');
    expect(formatFromBytes(bytes('<?xml version="1.0"?><svg></svg>'))).toBe('svg');
    expect(formatFromBytes(bytes('<!DOCTYPE html><html></html>'))).toBe('html');
    expect(formatFromBytes(bytes('<?xml version="1.0"?><root/>'))).toBe('xml');
    expect(formatFromBytes(bytes('{\\rtf1\\ansi hello}'))).toBe('rtf');
    expect(formatFromBytes(bytes('From: a@example.com\nSubject: hi\n\nbody'))).toBe('eml');
    expect(formatFromBytes(bytes('just some words'))).toBeNull();
  });
});

describe('detectFormat', () => {
  const data = bytes('%PDF-1.4');

  it('prefers the explicit format, then the extension, then MIME, then bytes', () => {
    expect(detectFormat({ name: 'x.docx', data, explicit: 'txt' })).toBe('txt');
    expect(['a.docm', 'a.dotx', 'a.dotm'].map((name) => detectFormat({ name, data }))).toEqual(['docm', 'dotx', 'dotm']);
    expect(detectFormat({ name: 'x.csv', mime: 'application/vnd.ms-excel', data })).toBe('csv');
    expect(detectFormat({ name: 'download', mime: 'image/png', data })).toBe('png');
    expect(detectFormat({ name: 'download', mime: 'application/octet-stream', data })).toBe('pdf');
  });

  it('opens a Word document that was saved under the name of a rich text', () => {
    const word = zip(['[Content_Types].xml', 'word/document.xml']);
    expect(detectFormat({ name: 'letter.rtf', data: word })).toBe('docx');
    expect(detectFormat({ name: 'letter.rtf', data: bytes('{\\rtf1 hello}') })).toBe('rtf');
    expect(detectFormat({ name: 'letter.rtf', data: bytes('plain words') })).toBe('rtf');
  });
});

describe('expectedFormat', () => {
  it('goes by the name, URL or type, before the file is read', () => {
    expect(expectedFormat('https://example.com/plans/level-2.DWG?token=a.pdf')).toBe('dwg');
    expect(expectedFormat('/api/files/42', 'plan.dxf')).toBe('dxf');
    expect(expectedFormat('/api/files/42')).toBeNull();
    expect(expectedFormat(new File([], 'plan.dwg'))).toBe('dwg');
    expect(expectedFormat(new Blob([], { type: 'application/pdf' }))).toBe('pdf');
    expect(expectedFormat(bytes('AC1032'))).toBe('dwg');
  });
});

describe('unsupportedReason', () => {
  it('explains formats the viewer cannot show', () => {
    expect(unsupportedReason('deck.ppt')).toBeNull();
    expect(unsupportedReason('deck.pptx')).toBeNull();
    expect(unsupportedReason('old.doc')).toBeNull();
    expect(unsupportedReason('plan.dwg')).toBeNull();
  });
});

/** A zip with empty files of these names. */
function zip(names: string[], comment = '') {
  const letters = (text: string) => [...new TextEncoder().encode(text)];
  const short = (n: number) => [n & 255, n >> 8];
  const entry = (name: string) => [...short(name.length), 0, 0];
  const local = names.map((name) => [0x50, 0x4b, 3, 4, ...Array<number>(22).fill(0), ...entry(name), ...letters(name)]);
  const central = names.map((name) => [0x50, 0x4b, 1, 2, ...Array<number>(24).fill(0), ...entry(name), ...Array<number>(14).fill(0), ...letters(name)]);
  const [files, list] = [local.flat(), central.flat()];
  const end = [0x50, 0x4b, 5, 6, ...Array<number>(12).fill(0), ...short(files.length), 0, 0, ...short(comment.length), ...letters(comment)];
  return new Uint8Array([...files, ...list, ...end]).buffer;
}

/** A compound file whose list of names takes as many sectors as it needs. */
function compound(names: string[]) {
  const sectors = Math.ceil(names.length / 4);
  const view = new DataView(new ArrayBuffer(512 * (2 + sectors)));
  view.setUint32(0, 0xd0cf11e0);
  view.setUint16(30, 9, true);
  view.setUint32(48, 1, true); // the list starts in sector 1
  view.setUint32(76, 0, true); // the table of sectors is in sector 0
  for (let i = 1; i <= sectors; i++) view.setUint32(512 + i * 4, i < sectors ? i + 1 : 0xfffffffe, true);
  names.forEach((name, i) => {
    const at = 1024 + i * 128;
    [...name].forEach((letter, k) => view.setUint16(at + k * 2, letter.charCodeAt(0), true));
    view.setUint16(at + 64, name.length * 2 + 2, true);
  });
  return view.buffer;
}

describe('files of Office 97 to 2003', () => {
  const deck = compound(['Root Entry', 'Current User', 'Pictures', 'SummaryInformation', 'a', 'b', 'c', 'd', 'PowerPoint Document']);

  it('are known by the names in them', () => {
    expect(formatFromBytes(deck)).toBe('ppt');
    expect(formatFromBytes(compound(['Root Entry', 'Workbook']))).toBe('xls');
    expect(formatFromBytes(compound(['Root Entry', '1Table', 'WordDocument']))).toBe('doc');
    expect(detectFormat({ name: 'letter.dot', data: deck.slice(0, 600) })).toBe('doc');
    expect(detectFormat({ name: 'download', data: deck })).toBe('ppt');
    expect(detectFormat({ name: 'deck.pps', data: deck })).toBe('pps');
    expect(detectFormat({ name: 'deck.xls', data: deck })).toBe('ppt');
    expect(detectFormat({ name: 'deck.pptx', data: deck })).toBe('pptx'); // the engine looks itself
    expect(detectFormat({ name: '', mime: 'application/vnd.ms-powerpoint', data: raw(0) })).toBe('ppt');
  });

  it('do not confuse other compound files, or damaged ones', () => {
    expect(formatFromBytes(compound(['Root Entry', '__properties_version1.0']))).not.toBe('ppt');
    expect(formatFromBytes(compound(['Root Entry', 'constructor']))).toBeNull();
    for (let length = 0; length < deck.byteLength; length += 97) expect(() => formatFromBytes(deck.slice(0, length))).not.toThrow();
    const endless = new DataView(compound(['Root Entry', 'a']));
    endless.setUint32(512 + 4, 1, true);
    expect(formatFromBytes(endless.buffer)).toBeNull();
    const nowhere = new DataView(compound(['Root Entry', 'a']));
    nowhere.setUint32(48, 0xffffffff, true);
    expect(formatFromBytes(nowhere.buffer)).toBeNull();
  });
});

describe('Office files', () => {
  const deck = zip(['[Content_Types].xml', '_rels/.rels', 'ppt/presentation.xml']);

  it('are known by their main part when the name says nothing', () => {
    expect(formatFromBytes(deck)).toBe('pptx');
    expect(detectFormat({ name: 'download', data: deck })).toBe('pptx');
    expect(detectFormat({ name: 'deck.zip', data: deck, mime: 'application/zip' })).toBe('pptx');
    expect(formatFromBytes(zip(['word/document.xml']))).toBe('docx');
    expect(formatFromBytes(zip(['xl/workbook.xml']))).toBe('xlsx');
    expect(formatFromBytes(zip(['xl/workbook.bin']))).toBe('xlsb');
    expect(formatFromBytes(zip(['PPT\\presentation.xml'], 'a comment behind the list'))).toBe('pptx');
  });

  it('open with the ending of another kind of document', () => {
    expect(detectFormat({ name: 'deck.docx', data: deck })).toBe('pptx');
    expect(detectFormat({ name: 'deck.pptx', data: zip(['word/document.xml']) })).toBe('docx');
    // Within a family the ending knows more than the content.
    expect(detectFormat({ name: 'deck.ppsx', data: deck })).toBe('ppsx');
    expect(detectFormat({ name: 'deck.potm', data: deck })).toBe('potx');
  });

  it('do not confuse other zips, or damaged ones', () => {
    expect(formatFromBytes(zip(['photos/1.jpg']))).toBeNull();
    expect(formatFromBytes(zip([]))).toBeNull();
    expect(formatFromBytes(deck.slice(0, 60))).toBeNull();
    expect(detectFormat({ name: 'deck.pptx', data: deck.slice(0, 60) })).toBe('pptx');
    const wrong = new Uint8Array(deck.slice(0));
    wrong.fill(255, wrong.length - 6, wrong.length - 2); // the list is said to be somewhere else
    expect(formatFromBytes(wrong.buffer)).toBeNull();
    expect(formatFromBytes(raw(0x50, 0x4b, 3, 4))).toBeNull();
  });
});

describe('families', () => {
  it('assigns every accepted extension a family', () => {
    for (const ext of ACCEPTED_EXTENSIONS) {
      const format = formatFromName(`file${ext}`);
      expect(format, ext).not.toBeNull();
      expect(formatFamily(format!)).toBeTruthy();
    }
    expect(formatFamily('dwg')).toBe('cad');
    expect(formatFamily('xlsb')).toBe('spreadsheet');
    expect(formatFamily('msg')).toBe('email');
    expect(formatFamily('ppsx')).toBe('slides');
  });
});

describe('engineFor', () => {
  it('tells programs apart that share an extension', () => {
    expect(engineFor('prt', bytes('#UGC:2 PART 1\n')).engine).toBe('creo');
    expect(engineFor('prt', raw(0xd0, 0xcf, 0x11, 0xe0)).engine).toBe('nx');
    expect(engineFor('asm', bytes('#UGC:2 ASSEMBLY 1\n')).engine).toBe('creo');
    expect(engineFor('asm', raw(0xd0, 0xcf, 0x11, 0xe0)).engine).toBe('solidedge');
    expect(engineFor('step', raw(1, 2, 3)).engine).toBe('step');
  });
});
