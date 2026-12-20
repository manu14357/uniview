// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { contentPolicy, hasRemoteContent, wrapUntrustedHtml } from '../../src/renderers/text/SafeFrame';
import { escapeHtml, sanitizeTree } from '../../src/utils/sanitize';

describe('sanitizeTree', () => {
  it('removes scripts, handlers and javascript: links', () => {
    const root = document.createElement('div');
    root.innerHTML =
      '<p onclick="steal()">Hi <a href="javascript:alert(1)">bad</a> <a href="https://example.com">good</a></p>' +
      '<script>alert(1)</script><iframe src="https://example.com"></iframe><img src="x" onerror="alert(1)">' +
      '<img src="data:image/png;base64,AAAA"><svg><a xlink:href="javascript:alert(1)">x</a></svg>';
    sanitizeTree(root);
    const html = root.innerHTML;
    expect(html).not.toMatch(/script|iframe|onclick|onerror|javascript:/i);
    const good = root.querySelector('a[href="https://example.com"]')!;
    expect(good.getAttribute('target')).toBe('_blank');
    expect(good.getAttribute('rel')).toBe('noopener noreferrer');
    expect(root.querySelector('img[src^="data:"]')).not.toBeNull();
  });

  it('escapes text', () => {
    expect(escapeHtml('<a href="x">&\'')).toBe('&#60;a href=&#34;x&#34;&#62;&#38;&#39;');
  });
});

describe('untrusted HTML frame', () => {
  it('blocks network access unless remote content is allowed', () => {
    expect(contentPolicy(false)).toContain("default-src 'none'");
    expect(contentPolicy(false)).not.toContain('https:');
    expect(contentPolicy(true)).toContain('img-src data: blob: cid: https: http:');
  });

  it('detects remote images and styles but not links', () => {
    expect(hasRemoteContent('<img src="https://tracker.example/p.gif">')).toBe(true);
    expect(hasRemoteContent('<div style="background:url(//cdn.example/bg.png)">')).toBe(true);
    expect(hasRemoteContent('<link rel="stylesheet" href="https://cdn.example/a.css">')).toBe(true);
    expect(hasRemoteContent('<a href="https://example.com">site</a>')).toBe(false);
    expect(hasRemoteContent('<img src="data:image/png;base64,AA">')).toBe(false);
  });

  it('adds the policy to the head and strips refreshes and scripts', () => {
    const page = wrapUntrustedHtml(
      '<html><head><meta http-equiv="refresh" content="0;url=https://evil.example"><title>t</title></head><body><header>x</header><script>alert(1)</script></body></html>',
      false,
    );
    expect(page).toMatch(/<head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy"/);
    expect(page).not.toMatch(/refresh|<script/i);
    expect(page).toContain('<header>x</header>');
    expect(wrapUntrustedHtml('<p>fragment</p>', false)).toMatch(/^<!DOCTYPE html><html><head>.*<p>fragment<\/p>$/);
  });

  // Browsers connect to the address of a frame before the policy stops it.
  it('leaves no frames, however they are written', () => {
    for (const allowRemote of [false, true]) {
      const html = wrapUntrustedHtml(
        '<iframe src="https://t.example/1"></iframe><IFRAME\nsrc="https://t.example/2"></IFRAME><iframe/src="https://t.example/3"></iframe>' +
          '<ifr<script></script>ame src="https://t.example/4"></iframe><iframe srcdoc="&lt;iframe src=x&gt;"></iframe>' +
          '<frame src="https://t.example/5"><p>text after it</p>',
        allowRemote,
      );
      const page = new DOMParser().parseFromString(html, 'text/html');
      expect(page.querySelectorAll('iframe, frame')).toHaveLength(0);
      expect(page.querySelector('p')?.textContent).toBe('text after it');
    }
  });

  // The policy counts only in the head, so nothing of the page may come before it.
  it('puts the policy before everything else, whatever the page looks like', () => {
    for (const trick of [
      '<p><img src="https://t.example/p.gif"></p><head></head>',
      '<!-- <head> --><img src="https://t.example/p.gif">',
      '<a title="<head>"></a><img src="https://t.example/p.gif">',
      '<!DOCTYPE html PUBLIC "-//W3C//DTD HTML 4.01//EN"><html><body><img src="https://t.example/p.gif">',
    ]) {
      const page = new DOMParser().parseFromString(wrapUntrustedHtml(trick, false), 'text/html');
      expect(page.head.querySelector('meta[http-equiv="Content-Security-Policy"]'), trick).not.toBeNull();
      expect(page.head.querySelector('img')).toBeNull();
      expect(page.querySelector('img')).not.toBeNull();
    }
  });

  it('keeps the document type of the page, which decides its layout', () => {
    expect(wrapUntrustedHtml('\n<!doctype html public "x"><p>a</p>', false)).toMatch(/^\s*<!doctype html public "x"><html><head>/);
  });

  // Browsers connect for these links whatever the policy says.
  it('does not let a page look up or connect to addresses by itself', () => {
    const hint = '<LINK rel="dns-prefetch" href="//reader-1.t.example"><link/rel=preconnect href=https://t.example>';
    expect(wrapUntrustedHtml(hint, false)).not.toMatch(/<link/i);
    expect(wrapUntrustedHtml(hint, false)).toContain('x-dns-prefetch-control');
    expect(wrapUntrustedHtml('<link rel="stylesheet" href="https://t.example/a.css">', true)).toContain('<link');
  });

  it('is done at once with tags that never end', () => {
    const started = performance.now();
    wrapUntrustedHtml('<script '.repeat(100_000) + '<meta '.repeat(100_000), false);
    hasRemoteContent('<link '.repeat(100_000));
    expect(performance.now() - started).toBeLessThan(1000);
  });
});
