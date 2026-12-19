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
  // Links are fine; only things the page would fetch by itself count.
  return (
    /\b(src|srcset|background|poster)\s*=\s*["']?\s*(https?:)?\/\//i.test(html) ||
    /(url\(|@import)\s*["']?\s*(https?:)?\/\//i.test(html) ||
    /<link\b[^<>]*\bhref\s*=\s*["']?\s*(https?:)?\/\//i.test(html)
  );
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

/** Put untrusted HTML in a document of its own with a strict policy. */
export function wrapUntrustedHtml(html: string, allowRemote: boolean): string {
  const head =
    `<meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${contentPolicy(allowRemote)}">` +
    '<meta http-equiv="x-dns-prefetch-control" content="off">' +
    '<base target="_blank"><meta name="referrer" content="no-referrer">';
  // The sandbox refuses a refresh to another address; without it, quietly.
  let body = withoutScripts(html.replace(/<meta\b[^<>]+http-equiv\s*=\s*["']?refresh[^<>]*>/gi, ''));
  // The policy does not cover links that only look up or open a connection. As
  // a `meta` without meaning they can stay where they are.
  if (!allowRemote) body = body.replace(/<link(?=[\s/>])/gi, '<meta');
  // Frames never load, but browsers connect to their address before the policy
  // stops them. A `template` stays just as empty and asks for nothing.
  body = body.replace(/<(\/?)iframe(?=[\s/>])/gi, '<$1template').replace(/<frame(?=[\s/>])/gi, '<meta');
  const doctype = /^\s*<!doctype[^>]*>/i.exec(body)?.[0] ?? '';
  // The policy counts only in the head, so it comes before all of the page. The
  // parser adds the page's own `html`, `head` and `body` to the ones that are open.
  return `${doctype || '<!DOCTYPE html>'}<html><head>${head}${body.slice(doctype.length)}`;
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
