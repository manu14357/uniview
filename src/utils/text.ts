/** Decode bytes as text: honours a BOM, prefers UTF-8 and falls back to Windows-1252. */
export function decodeText(data: ArrayBuffer | Uint8Array): { text: string; encoding: string } {
  const bytes = data instanceof Uint8Array ? data : new Uint8Array(data);
  if (bytes[0] === 0xef && bytes[1] === 0xbb && bytes[2] === 0xbf) {
    return { text: new TextDecoder('utf-8').decode(bytes.subarray(3)), encoding: 'UTF-8' };
  }
  if (bytes[0] === 0xff && bytes[1] === 0xfe) {
    return { text: new TextDecoder('utf-16le').decode(bytes.subarray(2)), encoding: 'UTF-16 LE' };
  }
  if (bytes[0] === 0xfe && bytes[1] === 0xff) {
    return { text: new TextDecoder('utf-16be').decode(bytes.subarray(2)), encoding: 'UTF-16 BE' };
  }
  try {
    return { text: new TextDecoder('utf-8', { fatal: true }).decode(bytes), encoding: 'UTF-8' };
  } catch {
    return { text: new TextDecoder('windows-1252').decode(bytes), encoding: 'Windows-1252' };
  }
}

/** Split text into lines, accepting \n, \r\n and \r endings. */
export function splitLines(text: string): string[] {
  return text.split(/\r\n|\r|\n/);
}

const RTF_SKIP_DESTINATIONS = new Set([
  'fonttbl',
  'colortbl',
  'stylesheet',
  'info',
  'pict',
  'object',
  'header',
  'footer',
  'headerl',
  'headerr',
  'footerl',
  'footerr',
  'listtable',
  'listoverridetable',
  'rsidtbl',
  'generator',
  'xmlnstbl',
  'themedata',
  'colorschememapping',
  'latentstyles',
  'datastore',
  'mmathPr',
]);

/** Extract readable text from an RTF document. Formatting is dropped. */
export function rtfToText(rtf: string): string {
  const out: string[] = [];
  const stack: { skip: boolean; uc: number }[] = [];
  let skip = false;
  let uc = 1;
  let pendingSkip = 0;
  const windows1252 = new TextDecoder('windows-1252');
  let i = 0;
  const emit = (s: string) => {
    if (skip) return;
    if (pendingSkip > 0) {
      const drop = Math.min(pendingSkip, s.length);
      pendingSkip -= drop;
      s = s.slice(drop);
    }
    if (s) out.push(s);
  };
  while (i < rtf.length) {
    const ch = rtf[i];
    if (ch === '{') {
      stack.push({ skip, uc });
      i++;
    } else if (ch === '}') {
      const prev = stack.pop();
      if (prev) ({ skip, uc } = prev);
      i++;
    } else if (ch === '\\') {
      const next = rtf[i + 1];
      if (next === undefined) break;
      if (next === '\\' || next === '{' || next === '}') {
        emit(next);
        i += 2;
      } else if (next === "'") {
        const code = parseInt(rtf.slice(i + 2, i + 4), 16);
        if (!Number.isNaN(code)) emit(windows1252.decode(new Uint8Array([code])));
        i += 4;
      } else if (next === '*') {
        skip = true;
        i += 2;
      } else if (next === '~') {
        emit('\u00a0');
        i += 2;
      } else if (next === '-' || next === '_') {
        if (next === '_') emit('-');
        i += 2;
      } else if (next === '\n' || next === '\r') {
        emit('\n');
        i += 2;
      } else {
        const match = /^([a-zA-Z]+)(-?\d+)? ?/.exec(rtf.slice(i + 1, i + 40));
        if (!match) {
          i += 2;
          continue;
        }
        const [all, word, param] = match;
        i += 1 + all.length;
        if (RTF_SKIP_DESTINATIONS.has(word)) skip = true;
        else if (word === 'par' || word === 'line' || word === 'sect' || word === 'page') emit('\n');
        else if (word === 'row') emit('\n');
        else if (word === 'tab' || word === 'cell') emit('\t');
        else if (word === 'emdash') emit('—');
        else if (word === 'endash') emit('–');
        else if (word === 'bullet') emit('•');
        else if (word === 'lquote') emit('‘');
        else if (word === 'rquote') emit('’');
        else if (word === 'ldblquote') emit('“');
        else if (word === 'rdblquote') emit('”');
        else if (word === 'uc' && param) uc = Number(param);
        else if (word === 'u' && param) {
          let code = Number(param);
          if (code < 0) code += 65536;
          emit(String.fromCharCode(code));
          pendingSkip = uc;
        }
      }
    } else if (ch === '\r' || ch === '\n') {
      i++;
    } else {
      let j = i;
      while (j < rtf.length && !'\\{}\r\n'.includes(rtf[j])) j++;
      emit(rtf.slice(i, j));
      i = j;
    }
  }
  return out
    .join('')
    .replace(/[ \t]+\n/g, '\n')
    .replace(/\n{3,}/g, '\n\n')
    .trim();
}

/** Pretty-print JSON, or return null when the text is not valid JSON. */
export function formatJson(text: string): string | null {
  try {
    return JSON.stringify(JSON.parse(text), null, 2);
  } catch {
    return null;
  }
}
