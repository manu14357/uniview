import { describe, expect, it } from 'vitest';
import { formatJson } from '../../src/renderers/text/formatJson';
import { MAX_HEIGHT, scrolled, toBar } from '../../src/renderers/text/longScroll';
import { findRows, goesOn, matchesIn, MAX_ROW, rowLabel, searchPattern, TextRows } from '../../src/renderers/text/rows';
import { decodePieces, decodeText } from '../../src/utils/encoding';

const rowsOf = (text: TextRows) => Array.from({ length: text.count }, (_, row) => text.row(row));
/** The lines of rows, put together again. */
const linesOf = (text: TextRows) => {
  const lines = Array<string>(text.lineCount).fill('');
  rowsOf(text).forEach((row, i) => (lines[text.lineOf?.[i] ?? i] += row));
  return lines;
};
/** Decodes bytes that come in pieces of `size`. */
async function inPieces(file: Uint8Array, size: number) {
  let text = new TextRows();
  const pieces = async function* () {
    for (let at = 0; at < file.length; at += size) yield file.slice(at, at + size).buffer;
  };
  const encoding = await decodePieces(pieces, (part) => text.add(part), () => (text = new TextRows()));
  text.finish();
  return { text, encoding };
}

const bytes = (hex: string) => Uint8Array.from(hex.match(/[0-9a-f]{2}/gi)!, (pair) => parseInt(pair, 16));
/** Bytes from text: a character is a byte. */
const raw = (text: string) => Uint8Array.from(text, (ch) => ch.charCodeAt(0));
const join = (...parts: Uint8Array[]) => Uint8Array.from(parts.flatMap((part) => [...part]));

/** Encodes text the slow way, by asking the decoder about every pair of bytes. */
const tables = new Map<string, Map<string, number[]>>();
function encode(text: string, encoding: string): Uint8Array {
  let table = tables.get(encoding);
  if (!table) {
    table = new Map();
    const decoder = new TextDecoder(encoding, { fatal: true });
    const add = (code: number[]) => {
      try {
        const ch = decoder.decode(Uint8Array.from(code));
        if ([...ch].length === 1 && !table!.has(ch)) table!.set(ch, code);
      } catch {
        // No character has this code.
      }
    };
    for (let first = 0; first < 256; first++) add([first]);
    if (!/1251|1252|koi8/.test(encoding)) {
      for (let first = 0x81; first < 0xff; first++) for (let second = 0x40; second < 0xff; second++) add([first, second]);
    }
    tables.set(encoding, table);
  }
  return Uint8Array.from([...text].flatMap((ch) => table.get(ch) ?? expect.fail(`no ${ch} in ${encoding}`)));
}

function utf16(text: string, little: boolean): Uint8Array {
  const out = new Uint8Array(text.length * 2);
  const view = new DataView(out.buffer);
  for (let i = 0; i < text.length; i++) view.setUint16(i * 2, text.charCodeAt(i), little);
  return out;
}

describe('decodeText', () => {
  it('honours byte order marks', () => {
    expect(decodeText(bytes('efbbbf6869'))).toEqual({ text: 'hi', encoding: 'UTF-8' });
    expect(decodeText(bytes('fffe68006900'))).toEqual({ text: 'hi', encoding: 'UTF-16 LE' });
    expect(decodeText(bytes('feff00680069'))).toEqual({ text: 'hi', encoding: 'UTF-16 BE' });
  });

  it('reads empty and very short files', () => {
    expect(decodeText(new Uint8Array(0))).toEqual({ text: '', encoding: 'UTF-8' });
    expect(decodeText(raw('a')).text).toBe('a');
    expect(decodeText(bytes('e9'))).toEqual({ text: 'é', encoding: 'Windows-1252' });
    expect(decodeText(bytes('ff')).text).toBe('ÿ');
  });

  it.each([
    ['shift_jis', 'Shift-JIS', '図面番号：A-100\r\n品名　シャフト\r\n熱処理　真空焼き入れ\r\n'],
    ['shift_jis', 'Shift-JIS', 'No,ﾌﾞﾋﾝ,数量\n1,ﾎﾞﾙﾄ M8,4\n'],
    ['shift_jis', 'Shift-JIS', 'ERROR 0x80 ファイルが見つかりません: C:\\temp\\a.txt\n'],
    ['shift_jis', 'Shift-JIS', 'Material;部品\n'],
    ['shift_jis', 'Shift-JIS', 'ﾊﾞﾙﾌﾞ ｼﾘﾝﾀﾞ ﾓｰﾀ\n'],
    ['euc-jp', 'EUC-JP', 'これは日本語の文章です。部品の一覧を見てください。\n'],
    ['gb18030', 'GB18030', '零件名称,数量,材料\n轴承座,4,不锈钢\n请注意：本图纸仅供参考。\n'],
    ['big5', 'Big5', '零件名稱,數量,材料\n軸承座,4,不鏽鋼\n請注意：本圖紙僅供參考。\n'],
    ['euc-kr', 'EUC-KR', '부품 이름,수량,재료\n베어링 하우징,4,스테인리스\n'],
    ['windows-1251', 'Windows-1251', 'Наименование;Количество\nПодшипник;4\nКорпус в сборе № 7\n'],
    ['windows-1251', 'Windows-1251', 'ЧЕРТЁЖ ОБЩЕГО ВИДА\n'],
    ['windows-1251', 'Windows-1251', 'ВАЛ, ГОСТ 1050 – «СТАЛЬ»\n'],
    ['koi8-r', 'KOI8-R', 'Привет, это письмо. Корпус подшипника.\n'],
    ['windows-1252', 'Windows-1252', 'Größe;Stück\nWelle Ø10 ±0,05;4\nÜbermaß à vérifier – “créé”\n'],
    ['windows-1252', 'Windows-1252', 'ÉTUDE GÉNÉRALE, CÔTÉ À DROITE\n'],
    ['windows-1252', 'Windows-1252', 'T = 20°C, 5 µm, 3 m², ½" pipe, © 2026, 10 €\n'],
    ['windows-1252', 'Windows-1252', 'Réf. pièce: fenêtre, où, ça\n'],
  ])('recognises %s', (encoding, name, text) => {
    expect(decodeText(encode(text, encoding))).toEqual({ text, encoding: name });
    // Also when the text beyond ASCII starts late.
    const late = 'line of a log\n'.repeat(5000) + text;
    expect(decodeText(encode(late, encoding))).toEqual({ text: late, encoding: name });
  });

  it('recognises UTF-16 without a mark', () => {
    for (const [little, encoding] of [[true, 'UTF-16 LE'], [false, 'UTF-16 BE']] as const) {
      for (const text of ['Part;Qty\r\nShaft;4\r\n', '品名 シャフト\r\n数量 4\r\n', 'Größe\r\n']) {
        expect(decodeText(utf16(text, little))).toEqual({ text, encoding });
      }
    }
  });

  it('does not take other files with zeros for UTF-16', () => {
    const binary = Uint8Array.from({ length: 4000 }, (_, i) => (i % 4 ? 0 : (i * 7) & 255));
    expect(decodeText(binary).encoding).not.toContain('UTF-16');
    expect(decodeText(raw('log line\n\0\0\0\0end\n!')).text).toContain('log line');
  });

  it('keeps UTF-8 that was cut, or has a few wrong bytes', () => {
    const text = 'Größe und Länge in µm, für das Übermaß\n';
    const whole = new TextEncoder().encode(text.repeat(5) + 'é');
    expect(decodeText(whole.subarray(0, -1))).toEqual({ text: text.repeat(5) + '\ufffd', encoding: 'UTF-8' });
    const damaged = decodeText(join(whole, raw('\xff'), whole));
    expect(damaged.encoding).toBe('UTF-8');
    expect(damaged.text).toContain('Übermaß');
  });

  it('reads Japanese that switches character sets with escape codes', () => {
    const { text, encoding } = decodeText(join(raw('Subject: \x1b$B'), bytes('467c4b5c'), raw('\x1b(B\n')));
    expect(text).toBe('Subject: 日本\n');
    expect(encoding).toBe('ISO-2022-JP');
  });

  it('believes what a page says of itself, unless the bytes say otherwise', () => {
    const page = (charset: string) => `<html><head><meta charset="${charset}"></head>`;
    // Polish, which the bytes alone do not show.
    expect(decodeText(join(raw(page('windows-1250')), bytes('b3f3647f'))).text).toContain('łód');
    const older = '<meta http-equiv="Content-Type" content="text/html; charset=Shift_JIS">';
    expect(decodeText(join(raw(older), bytes('9574'))).text).toContain('付');
    expect(decodeText(join(raw('<?xml version="1.0" encoding="ISO-8859-5"?><a>'), bytes('bfe0'))).text).toContain('Пр');
    expect(decodeText(new TextEncoder().encode(page('iso-8859-1') + 'é')).text).toContain('é');
    expect(decodeText(join(raw(page('utf-8')), raw('caf\xe9 '))).text).toContain('café');
    expect(decodeText(join(raw(page('no-such-thing')), raw('caf\xe9 '))).text).toContain('café');
    // Not in a text that only talks about it.
    expect(decodeText(join(raw('see charset=windows-1251: '), raw('caf\xe9 '))).text).toContain('café');
  });

  it('shows every byte of a binary file without failing', () => {
    const all = Uint8Array.from({ length: 5120 }, (_, i) => (i * 167 + (i >> 8) * 31) & 255);
    expect(decodeText(all).text.length).toBeGreaterThan(2000);
    // Russian by chance, but for the zeros.
    expect(decodeText(join(raw('\xc0\xc1\xc2\xc3 \xc4\xc5'), raw('\0\x01\0'))).encoding).toBe('Windows-1252');
  });
});

describe('rows of text', () => {
  it('accepts every line ending', () => {
    expect(rowsOf(TextRows.of('a\nb\r\nc\rd'))).toEqual(['a', 'b', 'c', 'd']);
    expect(rowsOf(TextRows.of('a\r\r\n\nb\n\r'))).toEqual(['a', '', '', 'b', '', '']);
    expect(rowsOf(TextRows.of(''))).toEqual(['']);
    expect(rowsOf(TextRows.of('\n'.repeat(99)))).toEqual(Array(100).fill(''));
  });

  it('keeps each line in a row of its own', () => {
    const text = TextRows.of('one\nthree\n');
    expect(text).toMatchObject({ count: 3, lineOf: null, lineCount: 3, longest: 5 });
    expect(rowsOf(text)).toEqual(['one', 'three', '']);
    expect([2, 0, 1].map((row) => text.row(row))).toEqual(['', 'one', 'three']);
    expect([0, 1, 2].map((row) => rowLabel(text, row))).toEqual(['1', '2', '3']);
    expect(goesOn(text, 0)).toBe(false);
  });

  it('shows all of a very long line, in pieces that keep characters whole', () => {
    const long = 'a' + '😀'.repeat(MAX_ROW);
    const text = TextRows.of(`first\n${long}\nlast`);
    const rows = rowsOf(text);
    expect(rows.length).toBe(5);
    expect(rows.slice(1, 4).join('')).toBe(long);
    for (const row of rows) {
      expect(row.length).toBeLessThanOrEqual(MAX_ROW);
      // Neither half of a pair alone.
      expect(row).not.toMatch(/(?<![\ud800-\udbff])[\udc00-\udfff]|[\ud800-\udbff](?![\udc00-\udfff])/);
    }
    expect(rows.map((_, row) => rowLabel(text, row))).toEqual(['1', '2', '', '', '3']);
    expect(rows.map((_, row) => goesOn(text, row))).toEqual([false, true, true, false, false]);
    expect(text.lineCount).toBe(3);
  });

  it('reads a file in pieces, wherever they are cut', async () => {
    const long = 'ab😀'.repeat(MAX_ROW);
    const text = `first é\r\n\r\n${long}\r\nlast\n日本\r`;
    const file = new TextEncoder().encode(text);
    for (const size of [4096, MAX_ROW, 30_001, file.length]) {
      const read = await inPieces(file, size);
      expect(read.encoding).toBe('UTF-8');
      expect(read.text.longest).toBeLessThanOrEqual(MAX_ROW);
      expect(linesOf(read.text)).toEqual(linesOf(TextRows.of(text)));
    }
    const short = 'é\r\nb\r\n\r\n日本語\nz';
    for (let size = 1; size < 12; size++) {
      const read = await inPieces(new TextEncoder().encode(short), size);
      expect([read.encoding, ...linesOf(read.text)]).toEqual(['UTF-8', 'é', 'b', '', '日本語', 'z']);
    }
    expect(rowsOf((await inPieces(new Uint8Array(0), 8)).text)).toEqual(['']);
  });

  it('starts again when a later piece is in another encoding', async () => {
    const old = await inPieces(raw('plain\nplain\ncaf\xe9 cr\xe8me\nna\xefve'), 6);
    expect([old.encoding, ...linesOf(old.text)]).toEqual(['Windows-1252', 'plain', 'plain', 'café crème', 'naïve']);
    const mail = await inPieces(join(raw('one\ntwo\n\x1b$B'), bytes('467c4b5c'), raw('\x1b(B\nend')), 5);
    expect([mail.encoding, ...linesOf(mail.text)]).toEqual(['ISO-2022-JP', 'one', 'two', '日本', 'end']);
    const wide = await inPieces(utf16('\ufeffa\n😀\u0a0ab\r\nc', true), 6);
    expect([wide.encoding, ...linesOf(wide.text)]).toEqual(['UTF-16 LE', 'a', '😀\u0a0ab', 'c']);
    // Cut off in the middle of its last character.
    const cut = await inPieces(new TextEncoder().encode('é\nü\n日本').subarray(0, -1), 4);
    expect([cut.encoding, ...linesOf(cut.text)]).toEqual(['UTF-8', 'é', 'ü', '日\ufffd']);
  });

  it('finds text as it is typed, in any case', () => {
    const rows = TextRows.of(['Über über', 'a.b', 'aXb', 'İstanbul ÜBER', ''].join('\n'));
    expect(findRows(rows, searchPattern('über'), 9)).toEqual([0, 3]);
    expect(findRows(rows, searchPattern('a.b'), 9)).toEqual([1]);
    expect(findRows(rows, searchPattern(' b '), 2)).toEqual([0, 1]);
    for (const query of ['(', '[a', '\\', '*', '-', '\ud83d', '{1}', 'a|b', '/']) {
      expect(findRows(TextRows.of(`x${query}x`), searchPattern(query), 1)).toEqual([0]);
    }
    expect(searchPattern('  ')).toBeNull();
    expect(findRows(rows, null, 9)).toEqual([]);
    expect(findRows(TextRows.of('a\n'.repeat(9)), searchPattern('a'), 4)).toEqual([0, 1, 2, 3]);
  });

  it('finds what lies across the cuts of a long line', () => {
    const line = `${'x'.repeat(MAX_ROW - 3)}needle${'y'.repeat(MAX_ROW - 6)} Needle`;
    const text = TextRows.of(`nee\n${line}\ndle`);
    const pattern = searchPattern('NEEDLE')!;
    expect(text.count).toBe(5);
    expect(findRows(text, pattern, 9)).toEqual([1, 2]);
    const found = rowsOf(text).map((row, i) => matchesIn(text, i, pattern).map(([from, to]) => row.slice(from, to)));
    expect(found).toEqual([[], ['nee'], ['dle', 'Ne'], ['edle'], []]);
  });
});

describe('scrolling through long text', () => {
  const view = 800;

  it('follows the element as long as that can be high enough', () => {
    const span = { total: 1_000_000, view };
    expect(toBar(1234, span)).toBe(1234);
    expect(scrolled({ bar: 0, top: 0 }, 5000, span)).toBe(5000);
  });

  it('reaches both ends and every place between', () => {
    const span = { total: 200_000_000, view };
    const end = span.total - view;
    expect(toBar(0, span)).toBe(0);
    expect(toBar(end, span)).toBe(MAX_HEIGHT - view);
    expect(scrolled({ bar: 5, top: 9000 }, 0, span)).toBe(0);
    expect(scrolled({ bar: 5, top: 9000 }, MAX_HEIGHT - view, span)).toBe(end);
    // Dragged to the middle.
    expect(scrolled({ bar: 0, top: 0 }, (MAX_HEIGHT - view) / 2, span)).toBeCloseTo(end / 2, 0);
  });

  it('moves the text by small steps as much as the wheel does', () => {
    const span = { total: 200_000_000, view };
    const start = { bar: toBar(1e8, span), top: 1e8 };
    expect(scrolled(start, start.bar + 100, span)).toBeCloseTo(1e8 + 100, 3);
    expect(scrolled(start, start.bar - 100, span)).toBeCloseTo(1e8 - 100, 3);
    expect(scrolled({ bar: 50, top: 20 }, 10, span)).toBe(0);
  });
});

describe('formatJson', () => {
  it('writes a line for each value', () => {
    expect(formatJson('{"a":[1,2],"b":{}, "c" : [ ] }')).toBe('{\n  "a": [\n    1,\n    2\n  ],\n  "b": {},\n  "c": []\n}');
    expect(formatJson(' 5 ')).toBe('5');
    expect(formatJson('"a\\"b,{"')).toBe('"a\\"b,{"');
    expect(formatJson('["\\\\",true,null,-1.5e3]')).toBe('[\n  "\\\\",\n  true,\n  null,\n  -1.5e3\n]');
  });

  it('changes nothing but the white space', () => {
    const text = '{"2":12345678901234567890,"1":1.10,"1":"\\u00e9"}';
    expect(formatJson(text)).toBe('{\n  "2": 12345678901234567890,\n  "1": 1.10,\n  "1": "\\u00e9"\n}');
  });

  it('agrees with the formatting of the browser', () => {
    const value = { a: [[], {}, [{}], 'x: {', { b: ['\\', '"'] }], 'k,"': null, n: -0.25 };
    expect(formatJson(JSON.stringify(value))).toBe(JSON.stringify(value, null, 2));
    expect(formatJson(JSON.stringify(value, null, '\t'))).toBe(JSON.stringify(value, null, 2));
  });

  it('gives null for what is not JSON, and is not upset by many brackets', () => {
    for (const text of ['', '{oops', '[1,]', '{"a":1}{"b":2}']) expect(formatJson(text)).toBeNull();
    const deep = formatJson('['.repeat(2000) + ']'.repeat(2000));
    expect(deep === null || deep.length < 2_000_000).toBe(true);
  });
});
