// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { contentPolicy, hasRemoteContent, wrapUntrustedHtml } from '../../src/renderers/text/SafeFrame';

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
    expect(hasRemoteContent('<svg><image width="5" xlink:href="https://cdn.example/a.png"/></svg>')).toBe(true);
    expect(hasRemoteContent('<p style="background:image-set(\'https://cdn.example/a.png\' 1x)">')).toBe(true);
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

  // Firefox asks for the pictures of a page before it follows the policy.
  it('leaves no address of a picture on the web, however it is written', () => {
    const at = '//t.example/';
    const remote = [
      `<img src="https:${at}">`,
      `<img srcset="https:${at} 1x">`,
      `<picture><source srcset="${at}"><img></picture>`,
      `<IMG alt="<>" SRC=' &#104;ttps:${at}'>`,
      `<img/srcset=${at}>`,
      `<image src="https:${at}">`,
      `<img srcset="data:image/gif;base64,AAAA 1x, https:${at} 2x">`,
      `<svg><title><img src="${at}"></title></svg><math><mtext><table><mglyph><style><img src="${at}">`,
      `<noscript><p title="</noscript><img src=${at}>"></noscript>`,
    ];
    for (const html of remote) {
      const page = new DOMParser().parseFromString(wrapUntrustedHtml(`<!doctype html><p>text</p>${html}`, false), 'text/html');
      for (const picture of page.querySelectorAll('img, source')) {
        const { src = '', srcset = '' } = Object.fromEntries(Array.from(picture.attributes, ({ name, value }) => [name, value]));
        expect(`${src} ${srcset}`, html).not.toContain('t.example');
      }
      expect(page.head.querySelector('meta[http-equiv="Content-Security-Policy"]'), html).not.toBeNull();
      expect(page.querySelector('p')?.textContent).toBe('text');
      expect(wrapUntrustedHtml(html, true), html).toContain(at);
    }
  });

  it('keeps the pictures that are in the page', () => {
    const own = '<img src="data:image/gif;base64,AAAA" srcset="data:image/gif;base64,AAAA 2x"><img src="cid:a@b"><img src="blob:x">';
    expect(wrapUntrustedHtml(own, false)).toContain(own);
    expect(wrapUntrustedHtml(`${own}<img src="https://t.example/" alt="Logo" width="9">`, false)).toContain(
      `${own}<img src="data:," alt="Logo" width="9">`,
    );
  });

  // Browsers connect for these links whatever the policy says.
  it('does not let a page look up or connect to addresses by itself', () => {
    const hint = '<LINK rel="dns-prefetch" href="//reader-1.t.example"><link/rel=preconnect href=https://t.example>';
    expect(wrapUntrustedHtml(hint, false)).not.toMatch(/<link/i);
    expect(wrapUntrustedHtml(hint, false)).toContain('x-dns-prefetch-control');
    expect(wrapUntrustedHtml('<link rel="stylesheet" href="https://t.example/a.css">', true)).toContain('<link');
    expect(wrapUntrustedHtml("<link href=a.css type=text/css rel = 'alternate stylesheet'>", true)).toContain('<link');
    expect(wrapUntrustedHtml(`${hint}<link rel=prefetch href="https://t.example/stylesheet">`, true)).not.toMatch(/<link/i);
  });

  it('does not let a relative address mean the site around the viewer', () => {
    const base = (html: string) => {
      const page = new DOMParser().parseFromString(wrapUntrustedHtml(html, true), 'text/html');
      return page.querySelector('base[href]')?.getAttribute('href');
    };
    expect(base('<a href="/logout">Unsubscribe</a>')).toBe('about:invalid');
    expect(base('<base href="/admin/">')).toBe('about:invalid');
    expect(base("<head><base target=_top href='https://x.example/a/'>")).toBe('https://x.example/a/');
  });

  it('opens links in a new tab, and those to a place in the page where they are', () => {
    const html = wrapUntrustedHtml(
      '<a href="https://x.example" target=_self>1</a><a class="x" href="#part-2">2</a><AREA target=_top href=https://x.example#a><a name=part-2>3</a><abbr>4</abbr>' +
        '<a title="href=#x" href="https://x.example/">5</a>',
      false,
    );
    const page = new DOMParser().parseFromString(html, 'text/html');
    const links = [...page.querySelectorAll('a, area')].map((a) => [a.getAttribute('target'), a.getAttribute('href')]);
    expect(links).toEqual([
      ['_blank', 'https://x.example'],
      ['_self', 'about:srcdoc#part-2'],
      ['_blank', 'https://x.example#a'],
      ['_blank', null],
      ['_self', 'about:srcdoc#x'], // never the address, which would open in the frame
    ]);
    expect(page.querySelector('abbr')?.textContent).toBe('4');
  });

  it('is done at once with tags that never end', () => {
    const started = performance.now();
    wrapUntrustedHtml('<script '.repeat(100_000) + '<meta '.repeat(100_000), false);
    hasRemoteContent('<link '.repeat(100_000));
    const blanks = ' '.repeat(300_000);
    for (const start of ['<img src=', 'url(', '<link href=']) hasRemoteContent(start + blanks);
    wrapUntrustedHtml(`<meta ${'http-equiv=refresh '.repeat(50_000)}`, false);
    wrapUntrustedHtml(`<a href=${blanks}<a ${'href '.repeat(50_000)}`, false);
    expect(performance.now() - started).toBeLessThan(1000);
  });
});
