import { viewOf } from './picture';

/**
 * Zstandard (RFC 8878), with which newer versions of Fusion pack their files.
 * Browsers unpack it only for downloads. For small data: all of it is kept in
 * memory, checksums are not looked at, and there are no dictionaries.
 */

const MAGIC = 0xfd2fb528;

class DamagedError extends Error {}

const highestBit = (n: number) => 31 - Math.clz32(n);

/** `count` bits from bit `at` on. Those outside of the data are 0. */
function bitsAt(data: Uint8Array, at: number, count: number): number {
  let value = 0;
  // No bitwise operators for the sum: there can be 32 bits and more.
  for (let bit = 0; bit < count; ) {
    const place = at + bit;
    const shift = place & 7;
    const taken = Math.min(8 - shift, count - bit);
    value += (((data[place >> 3] ?? 0) >> shift) & ((1 << taken) - 1)) * 2 ** bit;
    bit += taken;
  }
  return value;
}

/** Bits that are read from the end of the data to its start. */
class Backwards {
  at: number;
  constructor(private readonly data: Uint8Array) {
    const last = data[data.length - 1];
    if (!last) throw new DamagedError();
    this.at = (data.length - 1) * 8 + highestBit(last); // the highest bit marks the end
  }
  read(count: number): number {
    this.at -= count;
    return bitsAt(this.data, this.at, count);
  }
}

/** A table for finite state entropy: what each state stands for, and how to get to the next one. */
interface States {
  log: number;
  symbol: Uint8Array;
  bits: Uint8Array;
  base: Uint16Array;
}

function statesOf(shares: number[], log: number): States {
  const size = 1 << log;
  const states: States = { log, symbol: new Uint8Array(size), bits: new Uint8Array(size), base: new Uint16Array(size) };
  let end = size;
  shares.forEach((share, symbol) => {
    if (share < 0) states.symbol[--end] = symbol; // a rare one
  });
  const step = (size >> 1) + (size >> 3) + 3;
  let at = 0;
  shares.forEach((share, symbol) => {
    for (let i = 0; i < share; i++) {
      states.symbol[at] = symbol;
      do at = (at + step) & (size - 1);
      while (at >= end);
    }
  });
  const next = shares.map(Math.abs);
  for (let i = 0; i < size; i++) {
    const n = next[states.symbol[i]]++;
    states.bits[i] = log - highestBit(n);
    states.base[i] = (n << states.bits[i]) - size;
  }
  return states;
}

/** Reads a table from the start of `data`, and tells how many bytes it takes. */
function readStates(data: Uint8Array, mostLog: number, mostSymbols: number): [States, number] {
  const log = (data[0] & 15) + 5;
  if (log > mostLog) throw new DamagedError();
  const shares: number[] = [];
  let at = 4;
  for (let left = 1 << log; left > 0; ) {
    const bits = highestBit(left + 1) + 1;
    let value = bitsAt(data, at, bits);
    at += bits;
    const low = (1 << (bits - 1)) - 1;
    const spare = (1 << bits) - 2 - left;
    if ((value & low) < spare) {
      at--;
      value &= low;
    } else if (value > low) value -= spare;
    const share = value - 1;
    left -= Math.abs(share);
    shares.push(share);
    for (let more = share === 0 ? 3 : 0; more === 3; ) {
      more = bitsAt(data, at, 2);
      at += 2;
      for (let i = 0; i < more; i++) shares.push(0);
    }
    if (left < 0 || shares.length > mostSymbols || at > data.length * 8) throw new DamagedError();
  }
  return [statesOf(shares, log), (at + 7) >> 3];
}

interface Huffman {
  log: number;
  symbol: Uint8Array;
  bits: Uint8Array;
}

/** Reads the code of the literals from the start of `data`, and tells how many bytes it takes. */
function readHuffman(data: Uint8Array): [Huffman, number] {
  const weights: number[] = [];
  let length = data[0];
  if (length >= 128) {
    const count = length - 127;
    length = (count + 1) >> 1;
    for (let i = 0; i < count; i++) weights.push((data[1 + (i >> 1)] >> (i & 1 ? 0 : 4)) & 15);
  } else {
    const packed = data.subarray(1, 1 + length);
    const [states, start] = readStates(packed, 6, 255);
    const bits = new Backwards(packed.subarray(start));
    // Two states take turns; the data ends in the middle of a step.
    let [now, other] = [bits.read(states.log), bits.read(states.log)];
    while (weights.length < 255) {
      weights.push(states.symbol[now]);
      const next = states.base[now] + bits.read(states.bits[now]);
      if (bits.at < 0) {
        weights.push(states.symbol[other]);
        break;
      }
      [now, other] = [other, next];
    }
  }
  const sum = weights.reduce((total, weight) => total + (weight ? 1 << (weight - 1) : 0), 0);
  const log = sum ? highestBit(sum) + 1 : 0;
  const rest = (1 << log) - sum;
  // The last weight fills the table, so it is not written.
  if (log < 1 || log > 11 || rest & (rest - 1)) throw new DamagedError();
  weights.push(highestBit(rest) + 1);
  const code: Huffman = { log, symbol: new Uint8Array(1 << log), bits: new Uint8Array(1 << log) };
  let at = 0;
  for (let weight = 1; weight <= log; weight++) {
    weights.forEach((own, symbol) => {
      if (own !== weight) return;
      const end = at + (1 << (weight - 1));
      code.symbol.fill(symbol, at, end);
      code.bits.fill(log + 1 - weight, at, end);
      at = end;
    });
  }
  return [code, 1 + length];
}

function readLiterals(data: Uint8Array, { log, symbol, bits }: Huffman, out: Uint8Array) {
  const from = new Backwards(data);
  for (let i = 0; i < out.length; i++) {
    const place = bitsAt(data, from.at - log, log);
    out[i] = symbol[place];
    from.at -= bits[place];
  }
  if (from.at !== 0) throw new DamagedError();
}

/** What a code stands for: a start, and how many bits are added to it. */
type Codes = [start: number, bits: number][];

function codesOf(first: number, plain: number, bits: number[]): Codes {
  const codes: Codes = Array.from({ length: plain }, (_, i) => [first + i, 0]);
  let start = first + plain;
  for (const count of bits) {
    codes.push([start, count]);
    start += 2 ** count;
  }
  return codes;
}

const LITERAL_CODES = codesOf(0, 16, [1, 1, 1, 1, 2, 2, 3, 3, 4, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]);
const MATCH_CODES = codesOf(3, 32, [1, 1, 1, 1, 2, 2, 3, 3, 4, 4, 5, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]);

const times = (count: number, share: number) => Array<number>(count).fill(share);
/** For the lengths of literals, distances, and lengths of matches, as they are written in this order. */
const KINDS = [
  { most: 9, symbols: 36, log: 6, shares: [4, 3, ...times(11, 2), 1, 1, 1, ...times(9, 2), 3, 2, ...times(5, 1), ...times(4, -1)] },
  { most: 8, symbols: 32, log: 5, shares: [...times(6, 1), 2, 2, 2, ...times(15, 1), ...times(5, -1)] },
  { most: 9, symbols: 53, log: 6, shares: [1, 4, 3, ...times(6, 2), ...times(37, 1), ...times(7, -1)] },
];

/** Unpacks `data` to `size` bytes, or gives `null` if it is damaged. */
export function unzstd(data: Uint8Array, size: number): Uint8Array | null {
  try {
    return unpack(data, size);
  } catch (error) {
    if (error instanceof DamagedError || error instanceof RangeError) return null;
    throw error;
  }
}

function unpack(data: Uint8Array, size: number): Uint8Array {
  if (viewOf(data).getUint32(0, true) !== MAGIC) throw new DamagedError();
  const flags = data[4];
  const isSingle = (flags >> 5) & 1;
  if (flags & 3) throw new DamagedError(); // needs a dictionary
  let at = 5 + (isSingle ? 0 : 1) + [isSingle, 2, 4, 8][flags >> 6];

  const out = new Uint8Array(size);
  let written = 0;
  let huffman: Huffman | undefined;
  const tables: (States | undefined)[] = [];
  const distances = [1, 4, 8];

  const block = (bytes: Uint8Array) => {
    const kind = bytes[0] & 3;
    const form = (bytes[0] >> 2) & 3;
    let literals: Uint8Array;
    let next: number;
    if (kind < 2) {
      const [header, shift, bits] = [[1, 3, 5], [2, 4, 12], [1, 3, 5], [3, 4, 20]][form];
      const count = bitsAt(bytes, shift, bits);
      if (count > size) throw new DamagedError();
      next = header + (kind === 0 ? count : 1);
      literals = kind === 0 ? bytes.subarray(header, next) : new Uint8Array(count).fill(bytes[header]);
    } else {
      const [header, bits] = [[3, 10], [3, 10], [4, 14], [5, 18]][form];
      const [count, packed] = [bitsAt(bytes, 4, bits), bitsAt(bytes, 4 + bits, bits)];
      if (count > size) throw new DamagedError();
      next = header + packed;
      let streams = bytes.subarray(header, next);
      if (kind === 2) {
        const [code, length] = readHuffman(streams);
        huffman = code;
        streams = streams.subarray(length);
      }
      if (!huffman) throw new DamagedError();
      literals = new Uint8Array(count);
      if (form === 0) readLiterals(streams, huffman, literals);
      else {
        const part = (count + 3) >> 2;
        for (let i = 0, start = 6; i < 4; i++) {
          const end = i < 3 ? start + bitsAt(streams, i * 16, 16) : streams.length;
          readLiterals(streams.subarray(start, end), huffman, literals.subarray(i * part, i < 3 ? (i + 1) * part : count));
          start = end;
        }
      }
    }

    let used = 0;
    const copyLiterals = (count: number) => {
      if (used + count > literals.length) throw new DamagedError();
      out.set(literals.subarray(used, used + count), written); // a RangeError when it is too much
      used += count;
      written += count;
    };
    let sequences = bytes[next++];
    if (sequences === 255) {
      sequences = bytes[next] + (bytes[next + 1] << 8) + 0x7f00;
      next += 2;
    } else if (sequences >= 128) sequences = ((sequences - 128) << 8) + bytes[next++];
    if (sequences) {
      const modes = bytes[next++];
      KINDS.forEach(({ most, symbols, log, shares }, i) => {
        const mode = (modes >> (6 - 2 * i)) & 3;
        if (mode === 0) tables[i] = statesOf(shares, log);
        else if (mode === 1) tables[i] = { log: 0, symbol: bytes.slice(next, ++next), bits: new Uint8Array(1), base: new Uint16Array(1) };
        else if (mode === 2) {
          const [states, length] = readStates(bytes.subarray(next), most, symbols);
          tables[i] = states;
          next += length;
        }
      });
      const bits = new Backwards(bytes.subarray(next));
      const [literal, distance, match] = tables.map((states) => ({ states: states!, now: bits.read(states!.log) }));
      for (let left = sequences; left > 0; left--) {
        const power = distance.states.symbol[distance.now];
        const [matchStart, matchBits] = MATCH_CODES[match.states.symbol[match.now]] ?? [];
        const [literalStart, literalBits] = LITERAL_CODES[literal.states.symbol[literal.now]] ?? [];
        if (matchBits === undefined || literalBits === undefined || power > 31) throw new DamagedError();
        const value = 2 ** power + bits.read(power);
        const length = matchStart + bits.read(matchBits);
        const count = literalStart + bits.read(literalBits);
        if (left > 1) {
          for (const state of [literal, match, distance]) {
            const { base, bits: more } = state.states;
            state.now = base[state.now] + bits.read(more[state.now]);
          }
        }
        // The values up to 3 name one of the last distances.
        let back = value - 3;
        if (value > 3) distances.unshift(back);
        else {
          const which = value - 1 + (count ? 0 : 1);
          back = which === 3 ? distances[0] - 1 : distances[which];
          if (which > 0) {
            if (which < 3) distances.splice(which, 1);
            distances.unshift(back);
          }
        }
        distances.length = 3;
        copyLiterals(count);
        if (back < 1 || back > written || written + length > size) throw new DamagedError();
        for (let i = 0; i < length; i++, written++) out[written] = out[written - back];
      }
      if (bits.at !== 0) throw new DamagedError();
    }
    copyLiterals(literals.length - used);
  };

  for (let isLast = false; !isLast; ) {
    if (at + 3 > data.length) throw new DamagedError();
    const header = bitsAt(data, at * 8, 24);
    at += 3;
    isLast = (header & 1) === 1;
    const kind = (header >> 1) & 3;
    const length = header >> 3;
    if (kind === 1) {
      if (written + length > size) throw new DamagedError();
      out.fill(data[at++], written, (written += length));
      continue;
    }
    const bytes = data.subarray(at, at + length);
    if (bytes.length < length || kind === 3) throw new DamagedError();
    at += length;
    if (kind === 2) block(bytes);
    else {
      out.set(bytes, written);
      written += length;
    }
  }
  if (written !== size) throw new DamagedError();
  return out;
}
