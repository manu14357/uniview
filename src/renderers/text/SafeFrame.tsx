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
    /url\(\s*["']?\s*(https?:)?\/\//i.test(html) ||
    /<link\b[^>]*\bhref\s*=\s*["']?\s*(https?:)?\/\//i.test(html)
  );
}

/** Put untrusted HTML in a document of its own with a strict policy. */
export function wrapUntrustedHtml(html: string, allowRemote: boolean): string {
  const head =
    `<meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${contentPolicy(allowRemote)}">` +
    '<base target="_blank"><meta name="referrer" content="no-referrer">';
  // A refresh would let the frame navigate itself to any address.
  // Scripts could not run anyway; removing them keeps the console quiet.
  const body = html
    .replace(/<meta[^>]+http-equiv\s*=\s*["']?refresh[^>]*>/gi, '')
    .replace(/<script\b[\s\S]*?<\/script\s*>/gi, '');
  return /<head(\s[^>]*)?>/i.test(body)
    ? body.replace(/<head(\s[^>]*)?>/i, (m) => m + head)
    : `<!DOCTYPE html><html><head>${head}</head><body>${body}</body></html>`;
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
