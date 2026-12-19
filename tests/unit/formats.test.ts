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
    expect(unsupportedReason('deck.pptx')).toMatch(/PowerPoint/i);
    expect(unsupportedReason('old.doc')).toBeTruthy();
    expect(unsupportedReason('plan.dwg')).toBeNull();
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
