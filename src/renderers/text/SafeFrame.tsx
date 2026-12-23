import { useMemo } from 'react';

interface SafeFrameProps {
  html: string;
  title: string;
  /** Allow images, fonts and styles from the web. Off by default to stop tracking pixels. */
  allowRemote: boolean;
  className?: string;
}

/** Content Security Policy for untrusted HTML: no scripts, no network unless asked. */
export function contentPolicy(allowRemote: boolean): string {
  const remote = allowRemote ? ' https: http:' : '';
  return [
    "default-src 'none'",
    `img-src data: blob: cid:${remote}`,
    `media-src data: blob:${remote}`,
    `style-src 'unsafe-inline' data:${remote}`,
    `font-src data:${remote}`,
    "form-action 'none'",
  ].join('; ');
}

/** Whether HTML refers to anything on the web that the policy would block. */
export function hasRemoteContent(html: string): boolean {
  // Links are fine; only things the page would fetch by itself count. Blanks and
  // quotes are one set: apart, a long run of blanks is tried in every possible way.
  return (
    /\b(src|srcset|background|poster)\s*=[\s"']*(https?:)?\/\//i.test(html) ||
    /(url\(|@import|image-set\()[\s"']*(https?:)?\/\//i.test(html) ||
    /<(link|base|image|use|feimage)\b[^<>]*\bhref\s*=[\s"']*(https?:)?\/\//i.test(html)
  );
}

/**
 * Links open in a new tab, whatever the page wants: an address shown in the
 * frame itself would look like part of the document. A link to a place in the
 * page has to name this document, or it would mean the page around the viewer.
 * Of an attribute given twice, the first counts, so what is put in front wins.
 */
function withLinks(html: string): string {
  return html
    .replace(/<(a|area)(?=[\s/>])([^<>]*?[\s"'/]href\s*=[\s"']*#([^\s"'<>]*))/gi, '<$1 target="_self" href="about:srcdoc#$3"$2')
    .replace(/<(a|area)(?=[\s/>])(?! target="_self")/gi, '<$1 target="_blank"');
}

/**
 * Scripts could not run anyway; removing them keeps the console quiet. Not
 * one regular expression, which would try every unclosed script to the end.
 */
function withoutScripts(html: string): string {
  const start = /<script\b/gi;
  const end = /<\/script\s*>/gi;
  let kept = '';
  let from = 0;
  for (let open = start.exec(html); open; open = start.exec(html)) {
    end.lastIndex = open.index;
    if (!end.exec(html)) break;
    kept += html.slice(from, open.index);
    from = start.lastIndex = end.lastIndex;
  }
  return kept + html.slice(from);
}

/**
 * The address that relative ones in the page start from: its own, if it names
 * one on the web. Without any they would mean the site around the viewer, where
 * a link could do something for the person who is logged in. From `about:invalid`
 * they lead nowhere; Safari does not take `about:blank` for a start.
 */
function baseOf(html: string): string {
  return /<base\b[^<>]*\bhref\s*=[\s"']*(https?:\/\/[^\s"'<>]+)/i.exec(html)?.[1] ?? 'about:invalid';
}

const HAS_PICTURES = /<(img|image|source)(?=[\s/>])/i;
/** Addresses of pictures that are in the page itself. */
const OWN_PICTURE = /^[\0-\x20]*(data|blob|cid):/i;
const OWN_SET = /^\s*data:[^\s,]*,[^\s,]*(\s+[\d.]+[wx])?\s*$/i;

/** Takes the pictures on the web out of a page. Tells whether there were any. */
function dropRemotePictures(page: Document): boolean {
  let found = false;
  for (const element of page.querySelectorAll('img, source')) {
    const src = element.getAttribute('src');
    if (src !== null && !OWN_PICTURE.test(src)) {
      element.setAttribute('src', 'data:,'); // still a picture that is missing, with its text and size
      found = true;
    }
    const set = element.getAttribute('srcset');
    if (set !== null && !OWN_SET.test(set)) {
      element.removeAttribute('srcset');
      found = true;
    }
  }
  return found;
}

/**
 * Firefox asks for the pictures of a page before it follows the page's policy.
 * So their addresses must not be there. The browser's own parser finds them:
 * there are too many ways to write one.
 */
function withoutRemotePictures(html: string): string {
  if (!HAS_PICTURES.test(html) || typeof DOMParser === 'undefined') return html;
  const parse = (text: string) => new DOMParser().parseFromString(text, 'text/html');
  const page = parse(html);
  if (!dropRemotePictures(page)) return html;
  const doctype = /^\s*<!doctype[^>]*>/i.exec(html)?.[0] ?? '';
  const safe = doctype + page.documentElement.outerHTML;
  // A page can be made so that it reads differently once it was written out.
  return dropRemotePictures(parse(safe)) ? safe.replace(new RegExp(HAS_PICTURES, 'gi'), '<meta') : safe;
}

/** Put untrusted HTML in a document of its own with a strict policy. */
export function wrapUntrustedHtml(html: string, allowRemote: boolean): string {
  const head =
    `<meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${contentPolicy(allowRemote)}">` +
    '<meta http-equiv="x-dns-prefetch-control" content="off">' +
    `<base target="_blank" href="${baseOf(html)}">` +
    '<meta name="referrer" content="no-referrer">';
  // The sandbox refuses a refresh to another address; without it, quietly.
  let body = withoutScripts(
    html.replace(/<meta\b[^<>]*>/gi, (meta) => (/\bhttp-equiv\s*=[\s"']*refresh/i.test(meta) ? '' : meta)),
  );
  // The policy does not cover links that only look up or open a connection, and
  // allowed are pictures and styles, not other pages read in advance. As a
  // `meta` without meaning such links can stay where they are.
  const unwanted = allowRemote ? /<link(?=[\s/>])(?![^<>]*\brel\s*=[\s"']*(alternate\s+)?stylesheet)/gi : /<link(?=[\s/>])/gi;
  body = body.replace(unwanted, '<meta');
  // Frames never load, but browsers connect to their address before the policy
  // stops them. A `template` stays just as empty and asks for nothing.
  body = body.replace(/<(\/?)iframe(?=[\s/>])/gi, '<$1template').replace(/<frame(?=[\s/>])/gi, '<meta');
  body = withLinks(body);
  const doctype = /^\s*<!doctype[^>]*>/i.exec(body)?.[0] ?? '';
  // The policy counts only in the head, so it comes before all of the page. The
  // parser adds the page's own `html`, `head` and `body` to the ones that are open.
  const page = `${doctype || '<!DOCTYPE html>'}<html><head>${head}${body.slice(doctype.length)}`;
  return allowRemote ? page : withoutRemotePictures(page);
}

/**
 * Untrusted HTML in a sandboxed frame: scripts never run and the frame has
 * no access to the host page. Links open in a new tab.
 */
export function SafeFrame({ html, title, allowRemote, className }: SafeFrameProps) {
  const srcDoc = useMemo(() => wrapUntrustedHtml(html, allowRemote), [html, allowRemote]);
  return (
    <iframe
      className={className ?? 'uv-frame'}
      title={title}
      sandbox="allow-popups allow-popups-to-escape-sandbox"
      referrerPolicy="no-referrer"
      srcDoc={srcDoc}
    />
  );
}
