import { escapeHtml, unescapeHtml } from './html.mjs';

// Colours for code, by a few rules for each language. The first rule that fits at a place wins,
// so comments and strings come before the words that could be in them.
const STRING = /"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'/;
const SCRIPT = [
  ['comment', /\/\/[^\n]*|\/\*[\s\S]*?\*\//],
  ['string', new RegExp(`${STRING.source}|\`(?:\\\\.|[^\`\\\\])*\``)],
  // Not the types in `useState<File>`.
  ['tag', /(?<![\w)\]])<\/?[A-Za-z][\w.]*|\/>/],
  ['keyword', /\b(?:import|from|export|default|const|let|var|function|return|if|else|for|of|in|new|async|await|type|interface|extends|typeof|as|class|try|catch|throw|continue|break)\b(?!\s*[:=](?!=))/],
  ['constant', /\b(?:true|false|null|undefined|\d[\d_]*(?:\.\d+)?(?:e\d+)?)\b/],
  ['name', /\b[A-Za-z_$][\w$]*(?=\()/],
];
const RULES = {
  js: SCRIPT,
  ts: SCRIPT,
  tsx: SCRIPT,
  bash: [
    ['comment', /(?<=^|\s)#[^\n]*/],
    ['string', STRING],
    ['constant', /(?<=\s)--?[\w-]+/],
    ['name', /(?<=^|\n|&& )[\w./-]+/],
  ],
  html: [
    ['comment', /<!--[\s\S]*?-->/],
    ['tag', /<\/?[\w-]+|\/?>/],
    ['string', STRING],
  ],
  json: [
    ['name', /"(?:\\.|[^"\\])*"(?=\s*:)/],
    ['string', STRING],
    ['constant', /\b(?:true|false|null)\b|-?\b\d+(?:\.\d+)?\b/],
  ],
  css: [
    ['comment', /\/\*[\s\S]*?\*\//],
    ['string', STRING],
    ['keyword', /@[\w-]+/],
    ['name', /(?<=[{;]\s*)[\w-]+(?=\s*:)/],
    ['constant', /#[\da-f]{3,8}\b|-?\b\d+(?:\.\d+)?(?:px|rem|em|vh|vw|%|ms|s)?/i],
  ],
};

/** `code` and the answer are HTML: `<` is written as `&lt;`. */
export function highlight(code, language) {
  const text = unescapeHtml(code);
  const rules = RULES[language];
  if (!rules) return escapeHtml(text);
  const any = new RegExp(rules.map(([, { source }]) => `(${source})`).join('|'), language === 'css' ? 'gi' : 'g');
  let html = '';
  let end = 0;
  for (const match of text.matchAll(any)) {
    const kind = rules[match.slice(1).findIndex((found) => found !== undefined)][0];
    html += `${escapeHtml(text.slice(end, match.index))}<span class="c-${kind}">${escapeHtml(match[0])}</span>`;
    end = match.index + match[0].length;
  }
  return html + escapeHtml(text.slice(end));
}
