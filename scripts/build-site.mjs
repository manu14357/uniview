// Writes the website into docs/, from site/. Nothing but Node is needed.
//
//   npm run build:site
//   node scripts/build-site.mjs --allow-missing       a grey box where a picture is not there yet
//   node scripts/build-site.mjs --out C:/temp/site    somewhere else, to look at it
//
// A page with a broken link, a missing picture, a picture without words, an id that is
// there twice or a heading out of order stops the build.
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, posix, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { highlight } from './site/highlight.mjs';
import { escapeHtml, textOf } from './site/html.mjs';
import { sizeOfPicture } from './site/pictures.mjs';

const HOME = 'https://manu14357.github.io/uniview/';
const GROUPS = ['Desktop app', 'Library', 'Help'];

export function buildSite({ root, out = join(root, 'docs'), allowMissing = false }) {
  const site = join(root, 'site');
  const read = (...path) => readFileSync(join(site, ...path), 'utf8').replaceAll('\r\n', '\n');
  const errors = [];
  const warnings = new Set();

  // ── Reading ──────────────────────────────────────────────────────────────

  /** A page begins with a comment of lines such as `title: Install`. */
  const readPage = (folder, file) => {
    const [, head = '', body = ''] = /^\s*<!--\n([\s\S]*?)\n\s*-->([\s\S]*)$/.exec(read(folder, file)) ?? [];
    const facts = Object.fromEntries(head.split('\n').map((line) => [line.slice(0, line.indexOf(':')).trim(), line.slice(line.indexOf(':') + 1).trim()]));
    for (const needed of ['title', 'description']) if (!facts[needed]) errors.push(`site/${folder}/${file}: has no ${needed} in the comment at its top`);
    return { ...facts, file, body: body.trim() };
  };
  const pagesIn = (folder) =>
    readdirSync(join(site, folder))
      .filter((file) => file.endsWith('.html'))
      .map((file) => readPage(folder, file));

  const docs = pagesIn('docs').map((page) => ({ ...page, group: page.group ?? '', order: Number(page.order ?? 0) }));
  for (const { file, group, body } of docs) {
    if (!GROUPS.includes(group)) errors.push(`site/docs/${file}: the group has to be one of ${GROUPS.join(', ')}`);
    if (/<h1|<[a-z][^>]*\sstyle=/.test(body)) errors.push(`site/docs/${file}: no <h1> and no style="" here`);
  }
  docs.sort((a, b) => GROUPS.indexOf(a.group) - GROUPS.indexOf(b.group) || a.order - b.order || a.title.localeCompare(b.title));

  const features = JSON.parse(read('data', 'features.json'));
  const formats = JSON.parse(read('data', 'formats.json'));
  const icon = (name) => read('icons', `${name}.svg`).trim();

  // ── Pieces that pages ask for with {{name}} ──────────────────────────────

  const pieces = {
    features: () =>
      features
        .map(
          ({ group, items }) => `<section class="list-group" data-group>
  <h3>${escapeHtml(group)}</h3>
  <ul>
${items
  .map(
    ({ name, text, keys, only, words = '' }) =>
      `    <li data-words="${escapeHtml(words)}"><strong>${escapeHtml(name)}</strong>${only ? ` <small>${escapeHtml(only)}</small>` : ''}${keys ? ` ${keysOf(keys)}` : ''}<span>${escapeHtml(text)}</span></li>`,
  )
  .join('\n')}
  </ul>
</section>`,
        )
        .join('\n'),
    'features-count': () => String(features.reduce((sum, { items }) => sum + items.length, 0)),
    formats: () =>
      formats
        .map(
          ({ group, note, items }) => {
            const hasLogos = items.some(({ logo }) => logo);
            return `<section class="format-group" data-group>
  <h2 id="${slugOf(group)}">${escapeHtml(group)}</h2>
  <p>${note}</p>
  <div class="table"><table>
    <thead><tr><th scope="col">Format</th><th scope="col">Endings</th><th scope="col">What is shown</th><th scope="col">App</th><th scope="col">Library</th></tr></thead>
    <tbody>
${items
  .map(
    ({ name, logo, endings, text, only }) =>
      `      <tr><th scope="row">${hasLogos ? `<span class="maker">${logo ? `<img src="logos/${logo}.svg" alt="" />` : ''}</span>` : ''}${escapeHtml(name)}</th><td class="endings">${endings.map((ending) => `<code>${escapeHtml(ending)}</code>`).join(' ')}</td><td>${escapeHtml(text)}</td><td>${yesOrNo(true)}</td><td>${yesOrNo(only !== 'app')}</td></tr>`,
  )
  .join('\n')}
    </tbody>
  </table></div>
</section>`;
          },
        )
        .join('\n'),
    'formats-count': () => String(new Set(formats.flatMap(({ items }) => items.filter(({ only }) => only !== 'app').flatMap(({ endings }) => endings))).size),
    'docs-library': () => cardList('Library'),
    'docs-app': () => cardList('Desktop app'),
    'docs-help': () => cardList('Help'),
  };
  const yesOrNo = (is) => (is ? `<span class="yes">${icon('check')}<span class="hidden">Yes</span></span>` : '<span class="no"><span aria-hidden="true">–</span><span class="hidden">No</span></span>');
  const keysOf = (keys) => `<span class="keys">${keys.split('+').map((key) => `<kbd>${escapeHtml(key === 'plus' ? '+' : key)}</kbd>`).join('')}</span>`;
  const cardList = (group) =>
    `<ul class="doc-list">\n${docs
      .filter((page) => page.group === group)
      .map(({ file, title, description }) => `  <li><a href="${file}">${escapeHtml(title)}</a><p>${escapeHtml(description)}</p></li>`)
      .join('\n')}\n</ul>`;

  const fill = (html, values, where) =>
    html.replace(/\{\{([\w-]+)(?: ([\w-]+))?\}\}/g, (_, name, value) => {
      if (name === 'icon') return icon(value);
      if (name in values) return values[name];
      if (name in pieces) return pieces[name]();
      errors.push(`${where}: nothing is called {{${name}}}`);
      return '';
    });

  // ── What is done to each page ────────────────────────────────────────────

  /** Sizes, so that the page does not jump, and loading only when it comes near. */
  const withPictures = (html, page) =>
    html.replace(/<img\b([^>]*?)\s*\/?>/g, (tag, attributes) => {
      const source = /\ssrc="([^"]*)"/.exec(attributes)?.[1];
      if (!source || /^(data|https?):/.test(source)) return tag;
      const alt = /\salt="([^"]*)"/.exec(attributes)?.[1];
      const path = posix.normalize(posix.join(posix.dirname(page), source));
      const isLogo = path.startsWith('logos/');
      if (alt === undefined || (!alt && !isLogo)) errors.push(`${page}: ${path} has no words in alt=""`);
      const file = join(root, 'docs', path);
      const waits = /\sloading=/.test(attributes) || isLogo ? '' : ' loading="lazy" decoding="async"';
      const rest = attributes.replace(/\s(width|height)="[^"]*"/g, '');
      if (existsSync(file)) {
        const { width, height } = sizeOfPicture(readFileSync(file), path);
        return `<img${rest} width="${width}" height="${height}"${waits} />`;
      }
      (allowMissing ? warnings : { add: (text) => errors.push(text) }).add(`docs/${path} is missing`);
      const [width, height] = path.endsWith('/small.webp') ? [480, 900] : [1600, 1000];
      const box = `<svg xmlns='http://www.w3.org/2000/svg' width='${width}' height='${height}'><rect width='100%' height='100%' fill='#eef0f4'/><text x='50%' y='50%' text-anchor='middle' font-family='sans-serif' font-size='28' fill='#8a93a3'>${posix.basename(path)}</text></svg>`;
      return `<img${rest.replace(/\ssrc="[^"]*"/, ` src="data:image/svg+xml,${encodeURIComponent(box)}"`)} width="${width}" height="${height}" />`;
    });

  const LANGUAGES = { tsx: 'TSX', ts: 'TypeScript', js: 'JavaScript', bash: 'Terminal', html: 'HTML', json: 'JSON', css: 'CSS', text: 'Text' };
  const withCode = (html, page) =>
    html.replace(/<pre><code(?: data-lang="(\w+)")?>([\s\S]*?)<\/code><\/pre>/g, (_, language = 'text', code) => {
      if (!LANGUAGES[language]) errors.push(`${page}: code in "${language}", which is not one of ${Object.keys(LANGUAGES).join(', ')}`);
      return `<div class="code" data-code><p class="code-head">${LANGUAGES[language] ?? language}</p><pre><code>${highlight(code.replace(/^\n|\s+$/g, ''), language)}</code></pre></div>`;
    });

  /** The fragments of the docs are plain; what they need besides is added here. */
  const withHeadings = (html) => {
    const used = new Set([...html.matchAll(/\sid="([^"]+)"/g)].map(([, id]) => id));
    const headings = [];
    const body = html.replace(/<h([23])([^>]*)>([\s\S]*?)<\/h\1>/g, (_, level, attributes, inner) => {
      let id = /\sid="([^"]+)"/.exec(attributes)?.[1];
      if (!id) {
        const base = slugOf(textOf(inner));
        for (let number = 1; !id || used.has(id); number++) id = number > 1 ? `${base}-${number}` : base;
        used.add(id);
      }
      headings.push({ level: Number(level), id, inner });
      return `<h${level} id="${id}">${inner}<a class="anchor" href="#${id}" tabindex="-1" aria-hidden="true">#</a></h${level}>`;
    });
    return { body, headings };
  };
  const withTables = (html) => html.replace(/<table>([\s\S]*?)<\/table>/g, '<div class="table"><table>$1</table></div>');

  // ── Writing ──────────────────────────────────────────────────────────────

  const layout = read('layout.html');
  const docsLayout = read('docs-layout.html');
  const outputs = new Map();
  const write = (page, { title, description, active, kind, content }) => {
    const depth = page.split('/').length - 1;
    // GitHub shows the page for what is not found at any address, so only there links begin at the top.
    const base = page === '404.html' ? new URL(HOME).pathname : '../'.repeat(depth);
    const values = {
      title: escapeHtml(title),
      description: escapeHtml(description),
      address: HOME + page.replace(/(^|\/)index\.html$/, '$1'),
      site: HOME,
      base,
      kind,
      robots: page === '404.html' ? '<meta name="robots" content="noindex" />' : '',
      ...Object.fromEntries(['desktop', 'library', 'formats', 'docs', 'download'].map((name) => [`is-${name}`, name === active ? ' aria-current="page"' : ''])),
    };
    const html = fill(layout.replace('{{content}}', () => content), values, page);
    outputs.set(page, withPictures(withCode(html, page), page));
  };

  for (const { file, title, description, active, body } of pagesIn('pages')) write(file, { title, description, active, kind: `page-${file.replace('.html', '')}`, content: `<main id="content">\n${body}\n</main>` });

  const index = [];
  const menuFor = (current) =>
    `<a href="index.html"${current === 'index.html' ? ' aria-current="page"' : ''}>Overview</a>\n${GROUPS.map((group) => {
      const inGroup = docs.filter((page) => page.group === group);
      if (!inGroup.length) return '';
      return `<h2>${group === 'Library' ? 'React library' : group}</h2>\n<ul>\n${inGroup.map(({ file, title }) => `  <li><a href="${file}"${file === current ? ' aria-current="page"' : ''}>${escapeHtml(title)}</a></li>`).join('\n')}\n</ul>`;
    }).join('\n')}`;
  const start = readPage('.', 'docs-start.html');
  for (const [at, page] of [{ ...start, file: 'index.html', group: '' }, ...docs].entries()) {
    const { body, headings } = withHeadings(at ? withTables(page.body) : page.body);
    const [before, after] = at ? [docs[at - 2], docs[at]] : [];
    const step = (to, word, side) => (to ? `<a class="${side}" href="${to.file}"><small>${word}</small>${escapeHtml(to.title)}</a>` : '');
    const content = fill(
      docsLayout,
      {
        menu: menuFor(page.file),
        title: escapeHtml(page.title),
        description: escapeHtml(page.description),
        content: body,
        group: at ? `<p class="where">${page.group === 'Library' ? 'React library' : page.group}</p>` : '',
        here: headings.length > 1 && at ? `<details class="here"><summary>On this page</summary><nav aria-label="On this page"><p>On this page</p><ul>\n${headings.map(({ level, id, inner }) => `<li class="level-${level}"><a href="#${id}">${inner}</a></li>`).join('\n')}\n</ul></nav></details>` : '',
        steps: at ? `<nav class="steps" aria-label="Pages before and after">${step(before, 'Before', 'before')}${step(after, 'Next', 'after')}</nav>` : '',
      },
      `docs/${page.file}`,
    );
    write(`docs/${page.file}`, { title: at ? `${page.title} · UniView docs` : page.title, description: page.description, active: 'docs', kind: at ? 'page-docs' : 'page-docs page-docs-start', content });
    if (at) index.push(...sectionsOf(page, body));
  }

  const addresses = [...outputs.keys()].filter((page) => page !== '404.html').map((page) => HOME + page.replace(/(^|\/)index\.html$/, '$1'));
  const sitemap = `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${[...addresses, `${HOME}demo/`]
    .sort()
    .map((address) => `  <url><loc>${address}</loc></url>`)
    .join('\n')}\n</urlset>\n`;

  // What an earlier build left goes away, so that a page that was deleted does not stay.
  for (const old of ['docs', 'assets']) rmSync(join(out, old), { recursive: true, force: true });
  mkdirSync(join(out, 'docs'), { recursive: true });
  cpSync(join(site, 'assets'), join(out, 'assets'), { recursive: true });
  for (const [page, html] of outputs) writeFileSync(join(out, page), html);
  writeFileSync(join(out, 'sitemap.xml'), sitemap);
  writeFileSync(join(out, 'search.json'), JSON.stringify(index));
  // A page from a folder may not read a JSON file, but may run a script.
  writeFileSync(join(out, 'assets', 'search.js'), `window.siteSearch = ${JSON.stringify(index)};\n`);
  if (resolve(out) !== resolve(root, 'docs')) for (const folder of ['img', 'logos']) cpSync(join(root, 'docs', folder), join(out, folder), { recursive: true });

  // Only now, so that the pages can be looked at while something is missing.
  const mistakes = [...new Set([...errors, ...findMistakes(outputs, root)])];
  if (mistakes.length) throw new Error(`The website has ${mistakes.length === 1 ? 'a mistake' : `${mistakes.length} mistakes`}:\n${mistakes.map((mistake) => `  ${mistake}`).join('\n')}`);

  return { pages: [...outputs.keys()], warnings: [...warnings] };
}

const slugOf = (text) => text.toLowerCase().replace(/&\w+;/g, '').replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '');

/** For the search: each heading with the words below it. */
function sectionsOf({ file, title, group, description }, body) {
  return body
    .split(/(?=<h[23] id=")/)
    .map((part, at) => {
      const [, id, heading] = /^<h[23] id="([^"]+)">([\s\S]*?)<a class="anchor"/.exec(part) ?? [];
      const text = textOf(part.replace(/^<h([23])[\s\S]*?<\/h\1>/, ''));
      return { page: file, title, group, heading: heading ? textOf(heading) : '', id: id ?? '', text: at ? text : `${description} ${text}`.trim() };
    })
    .filter(({ heading, text }) => heading || text);
}

/** Links that lead nowhere, ids that are there twice, and headings that leave out a level. */
function findMistakes(outputs, root) {
  const errors = [];
  const ids = new Map([...outputs].map(([page, html]) => [page, [...html.matchAll(/\sid="([^"]+)"/g)].map(([, id]) => id)]));
  const top = new URL(HOME);
  for (const [page, html] of outputs) {
    const own = ids.get(page);
    for (const id of new Set(own.filter((id, at) => own.indexOf(id) !== at))) errors.push(`${page}: the id "${id}" is there twice`);
    const levels = [...html.replace(/<nav[\s\S]*?<\/nav>/g, '').matchAll(/<h([1-6])[\s>]/g)].map(([, level]) => Number(level));
    if (levels.filter((level) => level === 1).length !== 1) errors.push(`${page}: has to have one <h1>`);
    levels.forEach((level, at) => at && level > levels[at - 1] + 1 && errors.push(`${page}: a heading goes from h${levels[at - 1]} to h${level}`));

    for (const [, link] of html.replace(/<pre>[\s\S]*?<\/pre>/g, '').matchAll(/\s(?:href|src|data-src)="([^"]*)"/g)) {
      const target = new URL(link.replaceAll('&amp;', '&'), new URL(page, HOME));
      if (!link) errors.push(`${page}: a link without an address`);
      if (!target.href.startsWith(HOME)) {
        if (target.origin === top.origin) errors.push(`${page}: ${link} leaves the website`);
        continue;
      }
      let path = decodeURIComponent(target.pathname.slice(top.pathname.length));
      if (path.startsWith('demo/')) {
        const sample = target.searchParams.get('file');
        if (sample && !existsSync(join(root, 'demo/public/samples', sample))) errors.push(`${page}: the demo has no file ${sample}`);
        continue;
      }
      if (path === '' || path.endsWith('/')) path += 'index.html';
      const isThere = outputs.has(path) || ['sitemap.xml', 'search.json', 'assets/search.js'].includes(path) || existsSync(path.startsWith('assets/') ? join(root, 'site', path) : join(root, 'docs', path));
      if (!isThere || (path.endsWith('.html') && !outputs.has(path))) errors.push(`${page}: ${link} leads nowhere`);
      else if (target.hash.length > 1 && ids.has(path) && !ids.get(path).includes(decodeURIComponent(target.hash.slice(1)))) errors.push(`${page}: ${link} leads to a place that is not there`);
    }
  }
  return errors;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { argv } = process;
  const at = argv.indexOf('--out');
  try {
    const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
    const { pages, warnings } = buildSite({ root, out: at > 0 ? resolve(argv[at + 1]) : undefined, allowMissing: argv.includes('--allow-missing') });
    for (const warning of warnings) console.warn(`warning: ${warning}`);
    console.log(`${pages.length} pages written`);
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
