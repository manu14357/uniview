import { describe, expect, it } from 'vitest';
import {
  ACCEPTED_EXTENSIONS,
  FILE_PICKER_TYPES,
  detectFormat,
  expectedFormat,
  extensionOf,
  formatFamily,
  formatFromBytes,
  formatFromMime,
  formatFromName,
  formatNamed,
  isSupportedFormat,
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
    expect(extensionOf('plan.pdf?v=2.1')).toBe('pdf');
  });

  it('takes "#" and "?" in a file name for what they are', () => {
    expect(extensionOf('Part #3.step')).toBe('step');
    expect(extensionOf('Really? v1.2 #4.DOCX ')).toBe('docx');
    expect(detectFormat({ name: 'orders #3.csv', data: bytes('a,b') })).toBe('csv');
  });
});

describe('formatFromName and formatFromMime', () => {
  it('maps extensions, including aliases', () => {
    expect(formatFromName('a.tif')).toBe('tiff');
    expect(['A3 frame.DWT', 'office.dws'].map(formatFromName)).toEqual(['dwg', 'dwg']);
    expect(formatFromName('a.htm')).toBe('html');
    expect(formatFromName('a.yml')).toBe('yaml');
    expect(formatFromName('a.xyz')).toBeNull();
  });

  it('maps MIME types and ignores parameters', () => {
    expect(formatFromMime('application/pdf')).toBe('pdf');
    expect(formatFromMime('text/csv; charset=utf-8')).toBe('csv');
    expect(formatFromMime(undefined)).toBeNull();
  });

  it('knows no format by the name of something that every object has', () => {
    for (const word of ['constructor', '__proto__', 'toString', 'valueOf']) {
      expect(formatFromName(`a.${word}`), word).toBeNull();
      expect(formatFromMime(word), word).toBeNull();
      expect(unsupportedReason(`a.${word}`), word).toBeNull();
      expect(isSupportedFormat(word), word).toBe(false);
      expect(formatNamed(word), word).toBeNull();
    }
    expect(['tif', '.PDF', 'yml'].map(formatNamed)).toEqual(['tiff', 'pdf', 'yaml']);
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
    expect(formatFromBytes(bytes('From a@example.com Fri Dec 11 16:30:00 2026\nX-Id: 1\nTo: b@example.com\n\nhi'))).toBe('eml');
    expect(formatFromBytes(bytes('From here to 2026\nand on'))).toBeNull();
  });
});

describe('detectFormat', () => {
  it('knows files of triangles', () => {
    expect(['a.STL', 'a.obj', 'a.3mf'].map(formatFromName)).toEqual(['stl', 'obj', '3mf']);
    expect(['model/stl', 'model/obj', 'model/3mf'].map(formatFromMime)).toEqual(['stl', 'obj', '3mf']);
    expect(formatFromBytes(bytes('solid cube\r\n  facet normal 0 0 1\r\n'))).toBe('stl');
    expect(formatFromBytes(bytes('solid ground below the facet'))).toBeNull();
    // A 3MF file is an archive like those of Office.
    expect(detectFormat({ name: 'a.3mf', data: bytes('PK\u0003\u0004') })).toBe('3mf');
  });

  it('knows the display models of NX, a table with JT documents', () => {
    const table = (words: number[], size = 64) => {
      const data = new ArrayBuffer(size);
      words.forEach((word, i) => new DataView(data).setUint32(4 * i, word, true));
      return data;
    };
    // Version, count and zero; then for each body its number and where it starts.
    expect(detectFormat({ name: 'download', data: table([8, 2, 0, 501, 28, 502, 40]) })).toBe('jt');
    expect(detectFormat({ name: 'download', data: table([9, 1, 0, 501, 0, 28, 0]) })).toBe('jt');
    expect(detectFormat({ name: 'download', data: table([8, 2, 0, 501, 20, 502, 40]) })).toBeNull();
    expect(detectFormat({ name: 'download', data: table([0, 0, 0]) })).toBeNull();
  });

  const data = bytes('<?xml version="1.0"?><a/>');

  it('prefers the explicit format, then the extension, then MIME, then bytes', () => {
    expect(detectFormat({ name: 'x.docx', data, explicit: 'txt' })).toBe('txt');
    expect(['a.docm', 'a.dotx', 'a.dotm'].map((name) => detectFormat({ name, data }))).toEqual(['docm', 'dotx', 'dotm']);
    expect(detectFormat({ name: 'x.csv', mime: 'application/vnd.ms-excel', data })).toBe('csv');
    expect(detectFormat({ name: 'download', mime: 'image/png', data })).toBe('png');
    expect(detectFormat({ name: 'download', mime: 'application/octet-stream', data })).toBe('xml');
  });

  it('believes the first bytes when they are surely those of another kind', () => {
    const jpeg = raw(0xff, 0xd8, 0xff, 0xe0, 0, 0);
    const pdf = bytes('%PDF-1.4');
    expect(detectFormat({ name: 'scan.pdf', data: jpeg })).toBe('jpg');
    expect(detectFormat({ name: 'photo.heic', data: jpeg })).toBe('jpg');
    expect(detectFormat({ name: 'photo.heic', data: bytes('....ftypheic') })).toBeNull();
    expect(detectFormat({ name: 'scan.png', data: pdf })).toBe('pdf');
    expect(detectFormat({ name: 'report.docx', data: pdf })).toBe('pdf');
    expect(detectFormat({ name: 'download', mime: 'text/plain', data: pdf })).toBe('pdf');
    expect(detectFormat({ name: 'letter.doc', data: bytes('{\\rtf1 hi}') })).toBe('rtf');
    // Within a family, and for parts and drawings, the viewer looks itself.
    expect(detectFormat({ name: 'photo.png', data: jpeg })).toBe('png');
    expect(detectFormat({ name: 'part.step', data: pdf })).toBe('step');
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
    expect(expectedFormat('data:text/csv;base64,YS5wZGY=')).toBe('csv');
    expect(expectedFormat('data:text/html,<a href="x/a.pdf">a.pdf')).toBe('html');
    expect(expectedFormat('blob:https://example.com/3f0c.pdf')).toBeNull();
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

/**
 * A compound file whose list of names takes as many sectors as it needs.
 * `tree` gives the left and right neighbour and the first child of each name.
 */
function compound(names: string[], tree: [number, number, number][] = []) {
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
    tree[i]?.forEach((entry, k) => view.setUint32(at + 68 + k * 4, entry, true));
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

  it('are known by the names at the top, not by those of a table inside', () => {
    const none = 0xffffffff;
    const tree: [number, number, number][] = [[none, none, 2], [none, none, 3], [1, 4, none], [none, none, none], [none, none, none]];
    const letter = compound(['Root Entry', 'ObjectPool', '1Table', 'Workbook', 'WordDocument'], tree);
    expect(formatFromBytes(letter)).toBe('doc');
    expect(detectFormat({ name: 'letter.doc', data: letter })).toBe('doc');
    const mail = compound(['Root Entry', '__attach', '__nameid_version1.0', 'Workbook', '__properties_version1.0'], tree);
    expect(formatFromBytes(mail)).toBe('msg');
    expect(formatFromBytes(compound(['Root Entry', 'ObjectPool', '1Table', 'Workbook', 'Other'], tree))).toBeNull();
    // Neighbours in a circle.
    expect(formatFromBytes(compound(['Root Entry', 'a', 'b'], [[none, none, 1], [2, 1, 0], [1, 2, 0]]))).toBeNull();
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

describe('web pages saved for Word', () => {
  const read = (text: string, name: string, mime?: string) =>
    detectFormat({ name, mime, data: new TextEncoder().encode(text).buffer as ArrayBuffer });

  it('opens them as what they are', () => {
    const page = '\uFEFF<html xmlns:w="urn:schemas-microsoft-com:office:word"><body>Page</body></html>';
    expect(read(page, 'page.doc')).toBe('html');
    expect(read(page, '', 'application/msword')).toBe('html');
    const packed = 'Date: Mon, 1 Jan 2024 10:00:00 +0000\nSubject: Export\nMIME-Version: 1.0\n\n';
    expect(read(packed, 'wiki.doc')).toBe('eml');
    expect(read('not a page', 'a.doc')).toBe('txt');
    expect(read('not a page', 'a.docx')).toBe('docx');
    expect(read('PK broken', 'a.doc')).toBe('doc');
    expect(read('', 'a.doc')).toBe('doc');
  });

  it('leaves tables to the spreadsheet engine, which reads web pages itself', () => {
    expect(read('<html><table><tr><td>1</td></tr></table></html>', 'report.xls')).toBe('xls');
  });
});

describe('FILE_PICKER_TYPES', () => {
  it('lists what UniView opens, without the extensions that browsers refuse', () => {
    const offered = FILE_PICKER_TYPES.flatMap(({ accept }) => Object.values(accept).flat());
    for (const ext of ['.pdf', '.docx', '.xls', '.pptx', '.dwg', '.sldasm', '.3dm', '.step', '.png', '.msg']) expect(offered).toContain(ext);
    const left = ACCEPTED_EXTENSIONS.filter((ext) => !offered.includes(ext));
    expect(left.every((ext) => /[_-]/.test(ext))).toBe(true);
    expect(offered.some((ext) => /[_-]/.test(ext))).toBe(false);
  });
});
