/** Deeper levels are not moved in any further, or nested brackets would fill the memory with spaces. */
const MAX_INDENT = 100;

/** Where the string that starts at `from` ends. */
function endOfString(text: string, from: number): number {
  let end = text.indexOf('"', from + 1);
  for (;;) {
    let slashes = 0;
    while (text.charCodeAt(end - 1 - slashes) === 92) slashes++;
    if (slashes % 2 === 0) return end + 1;
    end = text.indexOf('"', end + 1);
  }
}

/**
 * JSON with a line for each value, or null when the text is not valid JSON.
 * Only the white space changes: reading the values and writing them again would
 * round long numbers and reorder keys.
 */
export function formatJson(text: string): string | null {
  try {
    JSON.parse(text);
  } catch {
    return null;
  }
  const out: string[] = [];
  let depth = 0;
  const newLine = () => '\n' + '  '.repeat(Math.min(depth, MAX_INDENT));
  const skipSpace = (from: number) => {
    let at = from;
    while (at < text.length && text.charCodeAt(at) <= 32) at++;
    return at;
  };
  for (let i = skipSpace(0); i < text.length; i = skipSpace(i)) {
    const ch = text[i];
    if (ch === '"') {
      const end = endOfString(text, i);
      out.push(text.slice(i, end));
      i = end;
    } else if (ch === '{' || ch === '[') {
      const next = skipSpace(i + 1);
      if (text[next] === '}' || text[next] === ']') {
        out.push(ch + text[next]);
        i = next + 1;
      } else {
        depth++;
        out.push(ch + newLine());
        i++;
      }
    } else if (ch === '}' || ch === ']') {
      depth--;
      out.push(newLine() + ch);
      i++;
    } else if (ch === ',') {
      out.push(ch + newLine());
      i++;
    } else if (ch === ':') {
      out.push(': ');
      i++;
    } else {
      let end = i + 1;
      while (end < text.length && !',]} \t\r\n'.includes(text[end])) end++;
      out.push(text.slice(i, end));
      i = end;
    }
  }
  return out.join('');
}
