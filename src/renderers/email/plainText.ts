/** A piece of a plain text: words, an address to follow, or lines quoted from an older message. */
export type TextPiece =
  | { kind: 'text'; text: string }
  | { kind: 'link'; text: string; href: string }
  | { kind: 'quote'; pieces: TextPiece[] };

// The mail address starts where its letters do: trying each letter of a long run takes forever.
const LINK = /\bhttps?:\/\/[^\s<>"'`{}|\\^[\]]+|\bwww\.[^\s<>"'`{}|\\^[\]]+\.[^\s<>"'`{}|\\^[\]]+|(?<![\w.+-])[\w.+-]+@[\w-]+(?:\.[\w-]+)+/gi;
const PUNCTUATION = ".,;:!?'*_";
/** Longer texts are shown as they are: every link and quote costs the page an element. */
const MAX_LENGTH = 400_000;

function withLinks(text: string): TextPiece[] {
  const pieces: TextPiece[] = [];
  let from = 0;
  for (const match of text.matchAll(LINK)) {
    // A full stop or bracket behind an address belongs to the sentence.
    let end = match[0].length;
    while (PUNCTUATION.includes(match[0][end - 1])) end--;
    let link = match[0].slice(0, end);
    if (link.endsWith(')') && !link.includes('(')) link = link.slice(0, -1);
    if (match.index > from) pieces.push({ kind: 'text', text: text.slice(from, match.index) });
    const href = /^https?:/i.test(link) ? link : /^www\./i.test(link) ? `https://${link}` : `mailto:${link}`;
    pieces.push({ kind: 'link', text: link, href });
    from = match.index + link.length;
  }
  if (from < text.length) pieces.push({ kind: 'text', text: text.slice(from) });
  return pieces;
}

/** Find the links and quotes in a plain text message. */
export function readPlainText(text: string): TextPiece[] {
  if (text.length > MAX_LENGTH) return [{ kind: 'text', text }];
  const pieces: TextPiece[] = [];
  // Runs of lines that start with ">" and runs of others, with their line ends.
  for (const run of text.match(/(?:^>[^\n]*(?:\n|$))+|(?:^(?!>)[^\n]*(?:\n|$))+/gm) ?? []) {
    if (run.startsWith('>')) pieces.push({ kind: 'quote', pieces: withLinks(run) });
    else pieces.push(...withLinks(run));
  }
  return pieces;
}
