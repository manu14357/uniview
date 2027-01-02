import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { buildSite } from '../../scripts/build-site.mjs';
import { highlight } from '../../scripts/site/highlight.mjs';
import { ACCEPTED_EXTENSIONS } from '../../src/core/formats';

const root = join(import.meta.dirname, '../..');
const temporary = mkdtempSync(join(tmpdir(), 'uniview-site-'));
const out = join(temporary, 'out');
const read = (path: string) => readFileSync(join(out, path), 'utf8');
let pages: string[] = [];

// It throws at a broken link, a picture without words, an id that is there twice and the like.
beforeAll(() => void ({ pages } = buildSite({ root, out, allowMissing: true })));
afterAll(() => rmSync(temporary, { recursive: true, force: true }));

describe('the website', () => {
  it('has its pages, and all of them in the sitemap', () => {
    for (const page of ['index.html', 'desktop.html', 'library.html', 'formats.html', 'download.html', '404.html', 'docs/index.html']) expect(pages).toContain(page);
    for (const page of pages) expect([page, existsSync(join(out, page))]).toEqual([page, true]);
    const listed = [...read('sitemap.xml').matchAll(/<loc>([^<]+)</g)].map(([, address]) => address);
    expect(listed).toHaveLength(pages.length);
    expect(listed).toContain('https://manu14357.github.io/uniview/');
    expect(listed.join()).not.toContain('404');
  });

  it('asks no other server for anything', () => {
    for (const page of pages) {
      const loaded = [...read(page).matchAll(/<(?:img|script|source|iframe)\b[^>]*?\s(?:src|srcset)="([^"]+)"|<link\b[^>]*rel="(?:stylesheet|icon)"[^>]*>/g)].map(([tag, source]) => source ?? /href="([^"]+)"/.exec(tag)![1]);
      expect([page, loaded.filter((source) => /^(https?:)?\/\//.test(source))]).toEqual([page, []]);
    }
    expect(read('assets/site.css')).not.toMatch(/url\(|@import/);
    expect(statSync(join(out, 'assets/site.css')).size).toBeLessThan(40_000);
  });

  it('names every ending that the viewer opens', () => {
    const data = JSON.parse(readFileSync(join(root, 'site/data/formats.json'), 'utf8')) as { items: { endings: string[]; only?: string }[] }[];
    const named = new Set(data.flatMap(({ items }) => items.filter(({ only }) => !only).flatMap(({ endings }) => endings)));
    expect([...named].sort()).toEqual([...ACCEPTED_EXTENSIONS].sort());
  });

  it('finds the places that its search leads to', () => {
    const index = JSON.parse(read('search.json')) as { page: string; id: string; text: string }[];
    expect(new Set(index.map(({ page }) => `docs/${page}`))).toEqual(new Set(pages.filter((page) => page.startsWith('docs/') && page !== 'docs/index.html')));
    for (const { page, id } of index) if (id) expect(read(`docs/${page}`)).toContain(` id="${id}"`);
  });
});

describe('the build of the website', () => {
  /** A small one of its own, with this on its first page. */
  const buildWith = (body: string) => {
    const other = mkdtempSync(join(temporary, 'other-'));
    cpSync(join(root, 'site'), join(other, 'site'), { recursive: true });
    for (const folder of ['pages', 'docs']) for (const file of readdirSync(join(other, 'site', folder))) rmSync(join(other, 'site', folder, file));
    const page = (title: string, more = '', text = '<h1>A</h1>') => `<!--\ntitle: ${title}\ndescription: About ${title}.\n${more}-->\n${text}\n`;
    for (const name of ['index', 'desktop', 'library', 'formats', 'download']) writeFileSync(join(other, 'site/pages', `${name}.html`), page(name, '', `<h1>A</h1>${name === 'index' ? body : ''}`));
    writeFileSync(join(other, 'site/docs/one.html'), page('One', 'group: Help\norder: 1\n', '<h2>First</h2><p>Text</p>'));
    writeFileSync(join(other, 'site/docs-start.html'), page('Docs', '', '<p>Start</p>'));
    mkdirSync(join(other, 'docs/img'), { recursive: true });
    cpSync(join(root, 'docs/img/word.webp'), join(other, 'docs/img/word.webp'));
    buildSite({ root: other });
    return readFileSync(join(other, 'docs/index.html'), 'utf8');
  };

  it('measures pictures and lets them wait', () => {
    expect(buildWith('<img src="img/word.webp" alt="A letter" />')).toContain('<img src="img/word.webp" alt="A letter" width="1120" height="744" loading="lazy" decoding="async" />');
  });

  it.each([
    ['a link to nowhere', '<a href="other.html">x</a>', 'other.html leads nowhere'],
    ['a link to a place that is not there', '<a href="docs/one.html#second">x</a>', 'docs/one.html#second leads to a place that is not there'],
    ['a sample that the demo does not have', '<a href="demo/?file=none.stp">x</a>', 'the demo has no file none.stp'],
    ['a missing picture', '<img src="img/none.webp" alt="None" />', 'docs/img/none.webp is missing'],
    ['a picture without words', '<img src="img/word.webp" />', 'img/word.webp has no words'],
    ['an id that is there twice', '<p id="a"></p><p id="a"></p>', 'the id "a" is there twice'],
    ['a heading that leaves out a level', '<h3>B</h3>', 'a heading goes from h1 to h3'],
    ['a piece that does not exist', '{{nothing}}', 'nothing is called {{nothing}}'],
  ])('stops at %s', (_, body, message) => {
    expect(() => buildWith(body)).toThrow(message);
  });
});

describe('the colours of code', () => {
  it('keeps the text as it is', () => {
    const code = `const a = useState&lt;File | null&gt;(null); // it's "a"\n&lt;UniView file={\`\${a}\`} /&gt;`;
    expect(highlight(code, 'tsx').replace(/<[^>]+>/g, '')).toBe(code.replaceAll('"', '&quot;'));
  });

  it('knows comments, texts and tags', () => {
    expect(highlight('// a "b"', 'js')).toBe('<span class="c-comment">// a &quot;b&quot;</span>');
    expect(highlight("import 'a';", 'tsx')).toBe(`<span class="c-keyword">import</span> <span class="c-string">'a'</span>;`);
    expect(highlight('useState&lt;File&gt;()', 'tsx')).not.toContain('c-tag');
    expect(highlight('&lt;UniView /&gt;', 'tsx')).toContain('<span class="c-tag">&lt;UniView</span>');
    expect(highlight('npm install univiewer # once', 'bash')).toBe('<span class="c-name">npm</span> install univiewer <span class="c-comment"># once</span>');
  });
});
