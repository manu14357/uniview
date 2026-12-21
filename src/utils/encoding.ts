/**
 * Which encoding bytes of text are in. Files seldom say: logs, part lists and
 * exports of older programs have only their bytes to go by.
 */

/** Names shown to the reader, by the names `TextDecoder` uses. */
const NAMES: Record<string, string> = {
  'utf-8': 'UTF-8',
  'utf-16le': 'UTF-16 LE',
  'utf-16be': 'UTF-16 BE',
  'windows-1252': 'Windows-1252',
  'windows-1251': 'Windows-1251',
  'koi8-r': 'KOI8-R',
  shift_jis: 'Shift-JIS',
  'euc-jp': 'EUC-JP',
  'iso-2022-jp': 'ISO-2022-JP',
  gbk: 'GBK',
  gb18030: 'GB18030',
  big5: 'Big5',
  'euc-kr': 'EUC-KR',
};

/** Characters beyond ASCII that are enough to decide. */
const ENOUGH = 3000;
/** Bytes looked at for those characters. */
const MAX_LOOK = 8 << 20;

const isLetter = (byte: number) => (byte | 0x20) >= 0x61 && (byte | 0x20) <= 0x7a;

/**
 * How well bytes fit an encoding: the mean over its characters beyond ASCII,
 * 1 for one that is common, less for a rare one, below 0 for one that should
 * not be there.
 */
type Fit = (bytes: Uint8Array) => number;

/** For encodings in which a character beyond ASCII takes two bytes. */
function pairs(judge: (lead: number, trail: number) => number, single?: (byte: number, before: number) => number): Fit {
  return (bytes) => {
    const end = Math.min(bytes.length, MAX_LOOK);
    let sum = 0;
    let count = 0;
    for (let i = 0; i < end && count < ENOUGH; i++) {
      const lead = bytes[i];
      if (lead < 0x80) continue;
      count++;
      const alone = single?.(lead, bytes[i - 1] ?? 0) ?? 0;
      if (alone) {
        sum += alone;
        continue;
      }
      // A file may have been cut in the middle of a character.
      if (i + 1 >= bytes.length) break;
      const value = judge(lead, bytes[i + 1]);
      sum += value;
      // What is no pair counts as one wrong byte, and the next may be right.
      if (value > WRONG) i++;
    }
    return count ? sum / count : 0;
  };
}

const WRONG = -3;
const between = (value: number, from: number, to: number) => value >= from && value <= to;

const shiftJis = pairs(
  (lead, trail) => {
    if (!between(trail, 0x40, 0xfc) || trail === 0x7f) return WRONG;
    if (lead === 0x82) return trail >= 0x4f ? 1 : WRONG; // digits, Latin, hiragana
    if (lead === 0x83) return trail <= 0x96 ? 1 : 0.2; // katakana, Greek
    if (lead === 0x81) return 0.9; // punctuation
    if (between(lead, 0x88, 0x97)) return 0.65; // everyday characters
    if (between(lead, 0x84, 0x87) || between(lead, 0x98, 0x9f) || between(lead, 0xe0, 0xea)) return 0.1;
    return between(lead, 0xed, 0xee) || between(lead, 0xfa, 0xfc) ? 0.1 : WRONG;
  },
  // Half-width katakana, one byte each. Their bytes are Russian capitals as
  // well, but the marks for voiced sounds come after some letters only.
  (byte, before) => {
    if (!between(byte, 0xa1, 0xdf)) return 0;
    if (byte < 0xde) return 0.6;
    return between(before, 0xb6, 0xc4) || between(before, 0xca, 0xce) || before === 0xb3 ? 1 : -0.5;
  },
);

const eucJp = pairs((lead, trail) => {
  if (lead === 0x8e) return between(trail, 0xa1, 0xdf) ? 0.3 : WRONG;
  if (!between(lead, 0xa1, 0xfe) || !between(trail, 0xa1, 0xfe)) return WRONG;
  if (lead === 0xa4 || lead === 0xa5) return 1;
  if (lead === 0xa1 || lead === 0xa3) return 0.9;
  return between(lead, 0xb0, 0xcf) ? 0.65 : 0.1;
});

const gb = pairs((lead, trail) => {
  if (!between(lead, 0x81, 0xfe) || trail === 0x7f || trail === 0xff) return WRONG;
  if (between(trail, 0x30, 0x39)) return -0.5; // the first half of one of four bytes
  if (trail < 0x40) return WRONG;
  if (trail < 0xa1 || lead < 0xa1) return -0.5; // rare characters
  if (lead <= 0xa3) return 0.9;
  if (lead <= 0xaf) return -0.3; // kana, frames
  return lead <= 0xd7 ? 1 : 0.2;
});

const big5 = pairs((lead, trail) => {
  if (!between(lead, 0xa1, 0xf9) || !(between(trail, 0x40, 0x7e) || between(trail, 0xa1, 0xfe))) return WRONG;
  if (lead <= 0xa3) return 0.9;
  if (lead <= 0xc6) return 1;
  return lead >= 0xc9 ? 0.2 : WRONG;
});

const eucKr = pairs((lead, trail) => {
  if (!between(lead, 0x81, 0xfe) || !between(trail, 0x41, 0xfe)) return WRONG;
  if (lead < 0xa1 || trail < 0xa1) return -0.5;
  if (lead <= 0xa3) return 0.9;
  return between(lead, 0xb0, 0xc8) ? 1 : -0.2;
});

/** For encodings with a byte for each character. `judge` also gets the bytes around it. */
function singles(judge: (byte: number, before: number, after: number, beforeThat: number) => number): Fit {
  return (bytes) => {
    const end = Math.min(bytes.length, MAX_LOOK);
    let sum = 0;
    let count = 0;
    for (let i = 0; i < end && count < ENOUGH; i++) {
      if (bytes[i] < 0x80) continue;
      count++;
      sum += judge(bytes[i], bytes[i - 1] ?? 0, bytes[i + 1] ?? 0, bytes[i - 2] ?? 0);
    }
    return count ? sum / count : 0;
  };
}

/** Western Europe: accented letters and signs stand alone between ASCII. */
const western = singles((byte, before, after, beforeThat) => {
  const neighbours = Number(before > 0x7f) + Number(after > 0x7f);
  if (byte >= 0xc0 && byte !== 0xd7 && byte !== 0xf7) {
    if (neighbours === 2 || (before > 0x7f && beforeThat > 0x7f)) return -1;
    return neighbours ? 0.5 : 1;
  }
  if (neighbours) return 0;
  // Letters such as š, œ and Ž, the euro, quotes and dashes.
  if (byte < 0xa0) return [0x80, 0x85, 0x91, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x99].includes(byte) ? 0.8 : -0.5;
  return 0.8;
});

/** Russian: whole words of letters, and no capital after a small letter. */
function cyrillic(isSmall: (byte: number) => boolean, isCapital: (byte: number) => boolean, signs: number[]): Fit {
  const isRussian = (byte: number) => isSmall(byte) || isCapital(byte);
  return singles((byte, before, after) => {
    if (signs.includes(byte)) return [before, after].every((next) => next < 0x80 || isRussian(next)) ? 0.5 : -0.5;
    if (!isRussian(byte) || isLetter(before) || isLetter(after)) return -1;
    if (isCapital(byte) && isSmall(before)) return -1;
    return isRussian(before) || isRussian(after) ? 0.95 : 0.3;
  });
}

const windows1251 = cyrillic(
  (byte) => byte >= 0xe0 || byte === 0xb8,
  (byte) => between(byte, 0xc0, 0xdf) || byte === 0xa8,
  [0xb9, 0xab, 0xbb, 0x97, 0x96, 0x93, 0x94, 0x84, 0x85, 0xa0, 0xb0, 0xb1],
);
const koi8 = cyrillic(
  (byte) => between(byte, 0xc0, 0xdf) || byte === 0xa3,
  (byte) => byte >= 0xe0 || byte === 0xb3,
  [0x9a, 0x9c, 0x80, 0x81],
);

/** At equal fit the first one wins. */
const CANDIDATES: [string, Fit][] = [
  ['windows-1252', western],
  ['shift_jis', shiftJis],
  ['euc-jp', eucJp],
  ['euc-kr', eucKr],
  ['gb18030', gb],
  ['big5', big5],
  ['windows-1251', windows1251],
  ['koi8-r', koi8],
];

function guessOldEncoding(bytes: Uint8Array): string {
  // A binary file fits one of them by chance only.
  if (bytes.subarray(0, 4096).includes(0)) return 'windows-1252';
  let best = 'windows-1252';
  let fit = 0.3;
  for (const [name, judge] of CANDIDATES) {
    const value = judge(bytes);
    if (value > fit) [best, fit] = [name, value];
  }
  return best;
}

/** Control characters, halves of pairs, private ones, and what stands for an error. */
const isOdd = (code: number) =>
  code < 9 || between(code, 14, 31) || between(code, 0x7f, 0x9f) || between(code, 0xd800, 0xf8ff) || between(code, 0xfffd, 0xffff);

/** UTF-16 without a mark at its start: every second byte of Latin text is zero. */
function unmarkedUtf16(bytes: Uint8Array): string | null {
  const look = bytes.subarray(0, 4096 & ~1);
  if (look.length < 4 || bytes.length % 2) return null;
  const zeros = [0, 0];
  for (let i = 0; i < look.length; i++) if (look[i] === 0) zeros[i % 2]++;
  const [first, second] = zeros;
  if (Math.max(first, second) < 1 || Math.min(first, second) * 8 > Math.max(first, second)) return null;
  const name = second > first ? 'utf-16le' : 'utf-16be';
  // Binary files have zeros as well, but little that can be read.
  const text = new TextDecoder(name).decode(look);
  let odd = 0;
  for (const ch of text) if (isOdd(ch.codePointAt(0)!)) odd++;
  return odd * 50 <= text.length ? name : null;
}

/** Whether bytes are UTF-8 but for a few, such as a log cut in the middle of a character. */
function mostlyUtf8(bytes: Uint8Array): boolean {
  let right = 0;
  let wrong = 0;
  const end = Math.min(bytes.length, MAX_LOOK);
  for (let i = 0; i < end; i++) {
    const byte = bytes[i];
    if (byte < 0x80) continue;
    const more = between(byte, 0xc2, 0xdf) ? 1 : between(byte, 0xe0, 0xef) ? 2 : between(byte, 0xf0, 0xf4) ? 3 : 0;
    let k = 0;
    while (k < more && between(bytes[i + k + 1] ?? 0, 0x80, 0xbf)) k++;
    if (more && k === more) right++;
    else wrong++;
    i += k;
  }
  return right > 0 && right >= wrong * 10;
}

/** The encoding an HTML or XML file says it is in. */
function declaredEncoding(bytes: Uint8Array): string | null {
  const head = new TextDecoder('windows-1252').decode(bytes.subarray(0, 2048));
  if (!/^\s*</.test(head)) return null;
  const label =
    /^\s*<\?xml[^>]*\bencoding\s*=\s*["']([\w.:-]+)/i.exec(head)?.[1] ??
    /<meta\b[^>]*\bcharset\s*=\s*["']?\s*([\w.:-]+)/i.exec(head)?.[1];
  if (!label) return null;
  try {
    const name = new TextDecoder(label).encoding;
    // It could not be read here if it were true, and UTF-8 was tried already.
    return name.startsWith('utf-') ? null : name;
  } catch {
    return null;
  }
}

/** The kind of UTF-16 that bytes are in, if they are. */
function wideEncoding(bytes: Uint8Array): string | null {
  if (bytes[0] === 0xff && bytes[1] === 0xfe) return 'utf-16le';
  if (bytes[0] === 0xfe && bytes[1] === 0xff) return 'utf-16be';
  return unmarkedUtf16(bytes);
}

/** Japanese mail and old systems switch character sets with escape codes, in ASCII. */
const hasEscapes = (text: string) => text.includes('\u001b$B') || text.includes('\u001b$@');

function read(bytes: Uint8Array, name: string) {
  return { text: new TextDecoder(name).decode(bytes), encoding: NAMES[name] ?? name };
}

/** Decode the bytes of a text file, in any of the encodings in common use. */
export function decodeText(data: ArrayBuffer | Uint8Array): { text: string; encoding: string } {
  const bytes = data instanceof Uint8Array ? data : new Uint8Array(data);
  const wide = wideEncoding(bytes);
  if (wide) return read(bytes, wide);
  let text: string;
  try {
    text = new TextDecoder('utf-8', { fatal: true }).decode(bytes);
  } catch {
    if (mostlyUtf8(bytes)) return read(bytes, 'utf-8');
    return read(bytes, declaredEncoding(bytes) ?? guessOldEncoding(bytes));
  }
  if (hasEscapes(text)) return read(bytes, 'iso-2022-jp');
  return { text, encoding: 'UTF-8' };
}

/** Where the last line that is complete ends, or the end of the bytes when none is. */
function lineEnd(bytes: Uint8Array, name: string): number {
  if (name.startsWith('utf-16')) {
    const low = name === 'utf-16le' ? 0 : 1;
    for (let at = (bytes.length & ~1) - 2; at >= 0; at -= 2) if (bytes[at + low] === 10 && bytes[at + 1 - low] === 0) return at + 2;
    return bytes.length;
  }
  // No encoding in use has these bytes within another character. A last \r may be half of \r\n.
  const end = bytes.at(-1) === 13 ? bytes.length - 1 : bytes.length;
  return bytes.lastIndexOf(10) + 1 || bytes.subarray(0, end).lastIndexOf(13) + 1 || end;
}

/**
 * Decode a file of any size, piece by piece: browsers hold at most about 512
 * million characters in a string, and 2 GB in a block of memory. `add` gets the
 * text in parts that end with a line, if there is one in them. `restart` is
 * called when the encoding turns out to be another, and all parts come again.
 */
export async function decodePieces(
  pieces: () => AsyncIterable<ArrayBuffer>,
  add: (text: string) => void,
  restart: () => void,
): Promise<string> {
  /** Reads with one encoding, or tells of a better one. */
  const attempt = async (known: string | null): Promise<string | null> => {
    let name = known;
    let decoder: TextDecoder | null = null;
    let rest = new Uint8Array(0);
    let start = rest;
    let hasOthers = false;
    const decode = (bytes: Uint8Array, isLast: boolean): string | null => {
      try {
        const text = decoder!.decode(bytes, { stream: !isLast });
        if (!name) {
          hasOthers ||= text.length < bytes.length;
          if (hasEscapes(text)) return 'iso-2022-jp';
        }
        if (text) add(text);
        return null;
      } catch {
        return hasOthers || mostlyUtf8(bytes) ? 'utf-8' : (declaredEncoding(start) ?? guessOldEncoding(bytes));
      }
    };
    for await (const piece of pieces()) {
      const more = new Uint8Array(piece);
      const bytes = rest.length ? new Uint8Array(rest.length + more.length) : more;
      if (rest.length) {
        bytes.set(rest);
        bytes.set(more, rest.length);
      }
      if (!decoder) {
        start = bytes.slice(0, 2048);
        name ??= wideEncoding(bytes);
        decoder = new TextDecoder(name ?? 'utf-8', { fatal: !name });
      }
      const end = lineEnd(bytes, name ?? 'utf-8');
      const better = decode(bytes.subarray(0, end), false);
      if (better) return better;
      rest = bytes.slice(end);
    }
    decoder ??= new TextDecoder();
    const better = decode(rest, true);
    if (better) return better;
    found = name ?? 'utf-8';
    return null;
  };
  let found = '';
  const better = await attempt(null);
  if (better) {
    restart();
    await attempt(better);
  }
  return NAMES[found] ?? found;
}
