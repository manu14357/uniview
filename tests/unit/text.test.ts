import { describe, expect, it } from 'vitest';
import { decodeText, formatJson, rtfToText, splitLines } from '../../src/utils/text';

describe('decodeText', () => {
  it('honours byte order marks', () => {
    expect(decodeText(new Uint8Array([0xef, 0xbb, 0xbf, 0x68, 0x69]))).toEqual({ text: 'hi', encoding: 'UTF-8' });
    expect(decodeText(new Uint8Array([0xff, 0xfe, 0x68, 0x00, 0x69, 0x00]))).toEqual({ text: 'hi', encoding: 'UTF-16 LE' });
    expect(decodeText(new Uint8Array([0xfe, 0xff, 0x00, 0x68, 0x00, 0x69]))).toEqual({ text: 'hi', encoding: 'UTF-16 BE' });
  });

  it('falls back to Windows-1252 for invalid UTF-8', () => {
    expect(decodeText(new TextEncoder().encode('café')).text).toBe('café');
    expect(decodeText(new Uint8Array([0x63, 0x61, 0x66, 0xe9]))).toEqual({ text: 'café', encoding: 'Windows-1252' });
  });
});

describe('splitLines', () => {
  it('accepts every line ending', () => {
    expect(splitLines('a\nb\r\nc\rd')).toEqual(['a', 'b', 'c', 'd']);
  });
});

describe('rtfToText', () => {
  it('keeps the text and drops formatting and tables of fonts', () => {
    const rtf =
      '{\\rtf1\\ansi{\\fonttbl{\\f0 Arial;}}{\\colortbl;\\red255\\green0\\blue0;}' +
      '\\f0\\fs24 Hello {\\b bold} world\\par Second\\tab line \\u8364?\\par caf\\\'e9 \\{braces\\}}';
    expect(rtfToText(rtf)).toBe('Hello bold world\nSecond\tline €\ncafé {braces}');
  });

  it('skips ignorable destinations', () => {
    expect(rtfToText('{\\rtf1 {\\*\\generator Writer;}Text}')).toBe('Text');
  });
});

describe('formatJson', () => {
  it('pretty-prints valid JSON and rejects the rest', () => {
    expect(formatJson('{"a":[1,2]}')).toBe('{\n  "a": [\n    1,\n    2\n  ]\n}');
    expect(formatJson('{oops')).toBeNull();
  });
});
