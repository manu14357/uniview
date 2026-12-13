// Browser stand-in for `iconv-lite`, which msgreader imports for code-page
// strings. The real package needs Node's Buffer; the build aliases it here.

/** Decode bytes in a WHATWG-supported encoding (windows-1252, shift_jis, ...). */
export function decode(bytes: Uint8Array, encoding: string): string {
  let decoder: TextDecoder;
  try {
    decoder = new TextDecoder(encoding);
  } catch {
    decoder = new TextDecoder('windows-1252');
  }
  return decoder.decode(bytes);
}

/** Encode text as UTF-8: msgreader only writes when it builds a message. */
export function encode(text: string): Uint8Array {
  return new TextEncoder().encode(text);
}

export function encodingExists(encoding: string): boolean {
  try {
    new TextDecoder(encoding);
    return true;
  } catch {
    return false;
  }
}

export default { decode, encode, encodingExists };
