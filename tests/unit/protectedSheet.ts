import { createHash } from 'node:crypto';

const words = (...list: number[]) => Buffer.from(Uint16Array.from(list).buffer);
const md5 = (...parts: Uint8Array[]) => createHash('md5').update(Buffer.concat(parts)).digest();

/** The first bytes of the RC4 cipher, which Node.js does not offer any more. */
function keyStream(key: Uint8Array, length: number): Buffer {
  const state = Uint8Array.from({ length: 256 }, (_, i) => i);
  const swap = (a: number, b: number) => ([state[a], state[b]] = [state[b], state[a]]);
  for (let i = 0, j = 0; i < 256; i++) {
    j = (j + state[i] + key[i % key.length]) % 256;
    swap(i, j);
  }
  let [i, j] = [0, 0];
  return Buffer.from(
    Array.from({ length }, () => {
      i = (i + 1) % 256;
      j = (j + state[i]) % 256;
      swap(i, j);
      return state[(state[i] + state[j]) % 256];
    }),
  );
}

/** A small `.xls` file of Excel 97 with `text` in A1, protected the way Excel did it. */
export function protectedXls(text: string, password: string): Buffer {
  const salt = Buffer.alloc(16, 7);
  const start = md5(Buffer.from(password, 'utf16le')).subarray(0, 5);
  const base = md5(Buffer.concat(Array<Buffer>(16).fill(Buffer.concat([start, salt])))).subarray(0, 5);
  const cipher = keyStream(md5(base, Buffer.alloc(4)), 1024); // the file is shorter than one block
  const hide = (data: Buffer, at: number) => Buffer.from(data.map((byte, i) => byte ^ cipher[at + i]));
  const verifier = Buffer.alloc(16, 9);
  const check = hide(Buffer.concat([verifier, md5(verifier)]), 0);

  let file = Buffer.alloc(0);
  /** `plain`: bytes that stay readable. */
  const record = (id: number, data: Buffer, plain = data.length) => {
    const from = file.length + 4;
    file = Buffer.concat([file, words(id, data.length), data.subarray(0, plain), hide(data.subarray(plain), from + plain)]);
  };
  const beginning = (kind: number) => record(0x809, words(0x600, kind, 0, 0, 0, 0, 0, 0));
  beginning(5);
  record(0x2f, Buffer.concat([words(1, 1, 1), salt, check]));
  const name = Buffer.from('Secrets');
  const sheetAt = file.length + 4 + 8 + name.length + 4;
  record(0x85, Buffer.concat([words(sheetAt, 0, 0), Buffer.from([name.length, 0]), name]), 4);
  record(0x0a, Buffer.alloc(0));
  beginning(0x10);
  record(0x204, Buffer.concat([words(0, 0, 0, text.length), Buffer.from([0]), Buffer.from(text, 'latin1')]), 0);
  record(0x0a, Buffer.alloc(0));
  return file;
}
