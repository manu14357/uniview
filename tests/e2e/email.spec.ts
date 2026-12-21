import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { expect, test, type Page } from '@playwright/test';

const OPENED = { timeout: 45_000 };

async function open(page: Page, name: string, content: string | Buffer) {
  await page.locator('input[type=file]').setInputFiles({ name, mimeType: '', buffer: Buffer.from(content) });
  await expect(page.locator('.info, .uv-problem').first()).toBeVisible(OPENED);
}

/** What the page asked of other computers, and what went wrong in it. */
function watch(page: Page) {
  const seen = { outside: [] as string[], errors: [] as string[] };
  page.on('request', (request) => {
    if (/^https?:/.test(request.url()) && !/\/\/localhost[:/]/.test(request.url())) seen.outside.push(request.url());
  });
  page.on('pageerror', (error) => seen.errors.push(error.message));
  return seen;
}

test('shows an attachment in the viewer and goes back to the message', async ({ page }) => {
  const seen = watch(page);
  await page.goto('./?file=site-report.eml');
  const subject = page.locator('.uv-email-subject');
  await expect(subject).toHaveText('Weekly site report', OPENED);
  await expect(page.locator('.uv-email-meta')).toContainText('Project Office <office@example.com>');
  await expect(page.frameLocator('.uv-email iframe').locator('img')).toHaveJSProperty('naturalWidth', 120);

  const saved = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Download orders.csv' }).click();
  expect((await saved).suggestedFilename()).toBe('orders.csv');

  await page.getByRole('button', { name: 'orders.csv 55 B' }).click();
  await expect(page.locator('.uv-email-opened .uv-toolbar')).toContainText('orders.csv', OPENED);
  await expect(subject).toHaveCount(0);
  await page.getByRole('button', { name: 'Back to the message' }).click();
  await expect(subject).toHaveText('Weekly site report');
  expect(seen).toEqual({ outside: [], errors: [] });
});

test('opens a message inside a message', async ({ page }) => {
  await page.goto('./');
  await open(
    page,
    'outer.eml',
    'Subject: Outer\nContent-Type: multipart/mixed; boundary=a\n\n--a\n\nSee below\n--a\nContent-Type: message/rfc822\n\nSubject: Inner\n\nHidden treasure\n--a--',
  );
  await page.getByRole('button', { name: /^Inner\.eml/ }).click();
  await expect(page.locator('.uv-email-opened')).toContainText('Hidden treasure', OPENED);
});

test('goes through the messages of a mailbox', async ({ page }) => {
  await page.goto('./');
  const message = (n: number) => `From a@example.com Fri Dec 11 16:30:0${n} 2026\nSubject: Number ${n}\n\nText ${n}\n\n`;
  await open(page, 'archive.mbox', message(1) + message(2) + message(3));
  const subject = page.locator('.uv-email-subject');
  await expect(subject).toHaveText('Number 1');
  await page.getByRole('button', { name: /next/i }).click();
  await expect(subject).toHaveText('Number 2');
  await expect(page.locator('.uv-email-text')).toContainText('Text 2');
});

/**
 * A computer on the web that counts who connects. What the browser reports is
 * no measure: it lists requests that the policy stopped, and does not list
 * connections that it opened without asking for anything.
 */
async function tracker() {
  const seen = { connections: 0, requests: [] as string[] };
  const server = createServer((request, response) => {
    seen.requests.push(request.url ?? '');
    response.setHeader('Content-Type', 'image/gif').end('GIF89a');
  });
  server.on('connection', () => seen.connections++);
  await new Promise<void>((ready) => server.listen(0, '127.0.0.1', ready));
  const close = () => (server.closeAllConnections(), server.close());
  return { seen, close, origin: `http://127.0.0.1:${(server.address() as AddressInfo).port}` };
}

test('keeps a hostile message from running or calling home until asked', async ({ page }) => {
  const { seen, origin, close } = await tracker();
  await page.goto('./');
  await open(
    page,
    'hostile.eml',
    `Subject: <img src=x onerror="document.title='owned'">
Content-Type: text/html

<p><img src="${origin}/before.gif"></p><!-- <head> -->
<html><head><link rel=stylesheet href="${origin}/a.css"><link rel=preconnect href="${origin}">
<meta http-equiv=refresh content="0;url=${origin}/moved">
<me<script></script>ta content=">" http-equiv=refresh content="0;url=${origin}/moved"></head>
<body onload="parent.document.title='owned'"><script>parent.document.title='owned'</script>
<style>@import "${origin}/b.css"; p{background:url(${origin}/c.gif)}</style>
<form action="${origin}/form"><button>Send</button></form>
<iframe src="${origin}/frame"></iframe><IFRAME
src="${origin}/frame"></IFRAME><iframe/src="${origin}/frame"></iframe>
<ifr<script></script>ame src="${origin}/frame"></iframe>
<iframe srcdoc="&lt;iframe src='${origin}/frame'&gt;&lt;/iframe&gt;"></iframe>
<svg><image href="${origin}/i.svg"/><foreignObject><iframe src="${origin}/frame"></iframe></foreignObject></svg>
<frameset><frame src="${origin}/frame"></frameset><object data="${origin}/o"></object><embed src="${origin}/e">
<video src="${origin}/v.mp4" poster="${origin}/p.gif" autoplay></video><input type=image src="${origin}/n.gif">
<p>Read me</p></body></html>`,
  );
  const frame = page.frameLocator('.uv-email iframe');
  await expect(frame.getByText('Read me')).toBeVisible();
  await frame.getByRole('button', { name: 'Send' }).click();
  await page.waitForTimeout(500);
  expect(seen).toEqual({ connections: 0, requests: [] });
  expect(await page.title()).not.toBe('owned');
  await expect(page.locator('.uv-email-subject')).toContainText('<img src=x');

  await page.getByRole('button', { name: 'Load images' }).click();
  await expect.poll(() => seen.requests).toContain('/before.gif');
  expect(seen.requests).not.toContain('/frame');
  close();
});

/** Ways around a filter that reads the page as text, which a parser sees otherwise. */
test('keeps a message from calling home that hides its addresses from a filter', async ({ page }) => {
  const { seen, origin, close } = await tracker();
  await page.goto('./');
  await open(
    page,
    'hidden.eml',
    `Subject: Hidden
Content-Type: text/html

<!--><iframe src="${origin}/1"></iframe>--><div title="></div><iframe src='${origin}/2'></iframe>">
<li<script></script>nk rel=preconnect href="${origin}"><link\frel=preconnect href="${origin}">
<noscript><iframe src="${origin}/3"></iframe><link rel=preconnect href="${origin}"></noscript>
<div><template shadowrootmode="open"><iframe src="${origin}/4"></iframe><style>@import "${origin}/4.css"</style></template></div>
<math><mtext><iframe src="${origin}/5"></iframe></mtext><annotation-xml encoding="text/html"><iframe src="${origin}/5"></iframe></annotation-xml></math>
<meta http-equiv="Content-Security-Policy" content="default-src *"><meta http-equiv="x-dns-prefetch-control" content="on">
<meta http-equiv="Link" content="<${origin}>; rel=preconnect"><base href="${origin}/"><img src="relative.gif">
<style>@\\69mport "${origin}/6.css";p{background:u\\72l(${origin}/6.gif);mask:image-set("${origin}/6.png" 1x)}</style>
<svg><image href="${origin}/7.gif"/><use href="${origin}/7#a"/><image><set attributeName="href" to="${origin}/7"/></image></svg>
<link rel="prefetch" href="${origin}/page"><link rel="prerender" href="${origin}/page"><p>Read me</p>`,
  );
  const frame = page.frameLocator('.uv-email iframe');
  await expect(frame.getByText('Read me')).toBeVisible();
  await page.waitForTimeout(500);
  expect(seen).toEqual({ connections: 0, requests: [] });

  await page.getByRole('button', { name: 'Load images' }).click();
  await expect.poll(() => seen.requests).toContain('/relative.gif');
  await expect.poll(() => seen.requests).toContain('/7.gif');
  expect(seen.requests.filter((url) => /^\/([1-5]|page)$/.test(url))).toEqual([]);
  close();
});

test('makes links and quotes of a plain text readable', async ({ page }) => {
  await page.goto('./');
  await open(page, 'plain.eml', 'Subject: Plain\n\nSee https://example.com/a.\n\n> older text\n');
  const link = page.locator('.uv-email-text a');
  await expect(link).toHaveAttribute('href', 'https://example.com/a');
  await expect(link).toHaveAttribute('rel', 'noopener noreferrer');
  await expect(page.locator('.uv-email-quote')).toContainText('> older text');
});

test('says what is wrong with a file that is no email', async ({ page }) => {
  await page.goto('./');
  await open(page, 'empty.eml', '');
  await expect(page.locator('.uv-error, .uv-panel').first()).toContainText(/empty/i);
  await open(page, 'picture.msg', Buffer.from([0x89, 0x50, 0x4e, 0x47, 0, 0, 0, 0, 1, 2, 3]));
  await expect(page.locator('.uv-problem')).toBeVisible();
});

test('survives files picked faster than they open', async ({ page }) => {
  const seen = watch(page);
  await page.goto('./');
  const input = page.locator('input[type=file]');
  for (let i = 0; i < 12; i++) {
    await input.setInputFiles({ name: `${i}.eml`, mimeType: '', buffer: Buffer.from(`Subject: Mail ${i}\n\n${i}`) });
  }
  await expect(page.locator('.uv-email-subject')).toHaveText('Mail 11', OPENED);
  expect(seen.errors).toEqual([]);
});
