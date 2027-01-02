const NAMED = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: ' ', ndash: '–', mdash: '—', middot: '·', times: '×', rarr: '→', hellip: '…', ldquo: '“', rdquo: '”', lsquo: '‘', rsquo: '’' };

export const escapeHtml = (text) => text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;');

export const unescapeHtml = (html) => html.replace(/&(?:#(\d+)|#x([\da-f]+)|(\w+));/gi, (whole, decimal, hex, name) => (name ? (NAMED[name] ?? whole) : String.fromCodePoint(decimal ? Number(decimal) : parseInt(hex, 16))));

/** The words of a piece of HTML. */
export const textOf = (html) =>
  unescapeHtml(html.replace(/<\/?(?:p|li|td|th|tr|pre|div|h\d|figure|figcaption|br)\b[^>]*>/g, ' ').replace(/<[^>]+>/g, ''))
    .replace(/\s+/g, ' ')
    .trim();
