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
    expect(wrapUntrustedHtml('<p>fragment</p>', false)).toMatch(/^<!DOCTYPE html><html><head>.*<body><p>fragment<\/p><\/body><\/html>$/);
  });
});
