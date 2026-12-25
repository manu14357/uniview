import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { expect, test, type Page } from '@playwright/test';

const OPENED = { timeout: 45_000 };

async function open(page: Page, name: string, content: string | Buffer) {
  await page.goto('./');
  await page.locator('input[type=file]').setInputFiles({ name, mimeType: '', buffer: Buffer.from(content) });
  await expect(page.locator('.info, .uv-problem').first()).toBeVisible(OPENED);
}

const find = (page: Page) => page.getByRole('searchbox', { name: 'Find in text' });

test('reaches the last line of a log longer than an element can be high', async ({ page }) => {
  const lines = 1_500_000;
  await open(page, 'long.log', Array.from({ length: lines }, (_, i) => `entry ${i + 1}`).join('\n'));
  const scroller = page.locator('.uv-text-scroll');
  await expect(page.getByText('entry 1', { exact: true })).toBeVisible();

  await scroller.evaluate((el) => (el.scrollTop = el.scrollHeight));
  await expect(page.getByText(`entry ${lines}`, { exact: true })).toBeInViewport();

  // A turn of the wheel moves by lines, not by pages.
  await scroller.evaluate((el) => (el.scrollTop = el.scrollHeight / 2));
  const firstShown = () =>
    scroller.evaluate((el) => {
      const top = el.getBoundingClientRect().top;
      const row = [...el.querySelectorAll('.uv-line')].find((line) => line.getBoundingClientRect().top >= top);
      return Number(row?.querySelector('.uv-line-no')?.textContent);
    });
  // Not the rows from the end, which are still there for a moment.
  await expect.poll(async () => Math.abs((await firstShown()) / lines - 0.5)).toBeLessThan(0.05);
  const before = await firstShown();
  await scroller.hover();
  await page.mouse.wheel(0, 100);
  await expect.poll(firstShown).toBe(before + 5);

  await find(page).fill('entry 1234567');
  await expect(page.locator('.uv-mark-active')).toBeInViewport();
  await expect(page.locator('.uv-mark-active')).toHaveText('entry 1234567');
});

test('shows and finds the end of a very long line', async ({ page }) => {
  await open(page, 'bundle.txt', `${'lorem ipsum '.repeat(50_000)}THE END\nsecond line`);
  await find(page).fill('the end');
  await expect(page.locator('.uv-mark-active')).toBeInViewport();
  await find(page).fill('second line');
  await expect(page.locator('.uv-mark-active')).toBeInViewport();
  await expect(page.locator('.uv-wline', { hasText: 'second line' }).locator('.uv-line-no')).toHaveText('2');
});

test('scrolls sideways to a match in a line that is not wrapped', async ({ page }) => {
  const line = (words: string) => `${'lorem ipsum '.repeat(700)}${words}${' dolor sit'.repeat(30)}`;
  // The last line is longer than a row, and cut into several.
  const lines = [...Array.from({ length: 2000 }, (_, i) => `entry ${i + 1}`), line('FAR AWAY'), 'near the start', 'lorem ipsum '.repeat(5500) + 'THE END'];
  await open(page, 'long.log', lines.join('\n'));
  await expect(page.getByRole('button', { name: 'Wrap long lines' })).toBeVisible();
  const mark = page.locator('.uv-mark-active');
  const scrolled = () => page.locator('.uv-text-scroll').evaluate((el) => el.scrollLeft);
  for (const words of ['far away', 'the end']) {
    await find(page).fill(words);
    await expect(mark).toHaveText(words.toUpperCase());
    await expect(mark).toBeInViewport({ ratio: 1 });
    expect(await scrolled()).toBeGreaterThan(1000);
  }
  // Back to the left, and not under the line numbers.
  await find(page).fill('near the');
  await expect(mark).toHaveText('near the');
  await expect.poll(scrolled).toBe(0);
  await find(page).fill('far away');
  await expect(mark).toBeInViewport({ ratio: 1 });
});

test('stays at a match while the text around it is laid out', async ({ page }) => {
  await open(page, 'bundle.txt', `${'lorem ipsum '.repeat(50_000)}THE END\n${'dolor sit '.repeat(50_000)}`);
  // Safari does not keep the place when text above the view gets another height, and
  // no text is as high as was guessed when its letters have another width.
  await page.addStyleTag({ content: '.uv-text-scroll { overflow-anchor: none; font-family: Arial, sans-serif !important; }' });
  await find(page).fill('the end');
  const mark = page.locator('.uv-mark-active');
  await expect(mark).toBeInViewport();
  // Two more frames: the blocks near the match are there by then.
  await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(done, 100)))));
  await expect(mark).toBeInViewport({ timeout: 1 });
  // The reader goes on from there.
  await page.locator('.uv-text-scroll').hover();
  await page.mouse.wheel(0, -3000);
  await expect(mark).not.toBeInViewport();
});

test('finds a match at the end of a line that is higher than the window', async ({ page }) => {
  await open(page, 'line.txt', `first\n${'lorem ipsum '.repeat(820)}THE END\nlast`);
  await page.setViewportSize({ width: 900, height: 500 });
  await find(page).fill('the end');
  await expect(page.locator('.uv-mark-active')).toBeInViewport();
});

test('keeps only the wrapped lines near the view in the page', async ({ page }) => {
  const line = 'A line that is long enough to take more than one row of the window when it is wrapped. '.repeat(4);
  await open(page, 'notes.txt', Array.from({ length: 60_000 }, (_, i) => `${i + 1}: ${line}`).join('\n'));
  await expect(page.getByText('1: A line').first()).toBeVisible();
  expect(await page.locator('.uv-wline').count()).toBeLessThan(1500);
  const scroller = page.locator('.uv-text-scroll');
  await scroller.evaluate((el) => (el.scrollTop = el.scrollHeight / 2));
  await expect
    .poll(() =>
      scroller.evaluate((el) => {
        const { top, bottom } = el.getBoundingClientRect();
        return [...el.querySelectorAll('.uv-wline')].some((row) => {
          const box = row.getBoundingClientRect();
          return box.bottom > top && box.top < bottom;
        });
      }),
    )
    .toBe(true);
  expect(await page.locator('.uv-wline').count()).toBeLessThan(1500);
  await find(page).fill('59999:');
  await expect(page.locator('.uv-mark-active')).toBeInViewport();
});

test('shows a rich text document with its formats, and as plain text to search', async ({ page }) => {
  await open(
    page,
    'letter.rtf',
    '{\\rtf1\\ansi\\ansicpg1252{\\fonttbl{\\f0 Arial;}}\\f0 Dear {\\b reader}\\par caf\\\'e9 \\u8364?\\par' +
      '\\trowd\\cellx2000\\cellx4000\\intbl Part\\cell Qty\\cell\\row\\pard Bye\\par}',
  );
  const words = page.locator('.uv-page-text').first();
  for (const word of ['Dear reader', 'café €', 'Part', 'Qty', 'Bye']) await expect(words).toContainText(word);
  await page.getByRole('button', { name: 'Show as plain text' }).click();
  await expect(page.locator('.uv-text')).toContainText('café €');
  await find(page).fill('QTY');
  await expect(page.locator('.uv-mark-active')).toHaveText('Qty');
  await page.getByRole('button', { name: 'Show formatted document' }).click();
  await expect(words).toContainText('Dear reader');
});

test('shows mail that Outlook wrapped in rich text as the page it was', async ({ page }) => {
  await open(page, 'mail.rtf', '{\\rtf1\\ansi\\fromhtml1{\\*\\htmltag <p>}\\htmlrtf \\par\\htmlrtf0 Hello{\\*\\htmltag </p><table><tr><td>}cell{\\*\\htmltag </td></tr></table>}}');
  await expect(page.frameLocator('iframe').locator('td')).toHaveText('cell');
});

test('shows a page in an old encoding', async ({ page }) => {
  const title = Buffer.from([0x95, 0x94, 0x95, 0x69]);
  await open(page, 'old.html', Buffer.concat([Buffer.from('<meta charset=shift_jis><h1>'), title, Buffer.from('</h1>')]));
  await expect(page.frameLocator('iframe').locator('h1')).toHaveText('部品');
});

test('links go to a place in the page, or to a new tab, but not to the site around the viewer', async ({ page, context }) => {
  await open(
    page,
    'links.html',
    '<a href="#end">Contents</a> <a href="/secret" target="_top">Relative</a> <a href="about:blank" target="_self">Outside</a>' +
      '<div style="height:4000px"></div><p id="end">The end</p>',
  );
  const frame = page.frameLocator('iframe');
  const address = page.url();
  const asked: string[] = [];
  context.on('request', (request) => asked.push(request.url()));
  await frame.getByText('Relative').click();
  await frame.getByText('Contents').click();
  await expect(frame.getByText('The end')).toBeInViewport();
  const nowhere = ['about:blank', '']; // WebKit has no address at all for a tab that led nowhere
  expect(context.pages().map((tab) => tab.url()).filter((url) => !nowhere.includes(url))).toEqual([address]);
  const opened = context.waitForEvent('page');
  await frame.getByText('Outside').click();
  await opened;
  await expect(frame.getByText('The end')).toBeAttached();
  expect(asked.filter((url) => url.includes('secret'))).toEqual([]);
});

test('a hostile page reaches nobody until asked', async ({ page }) => {
  // Requests that the policy stops are announced as well, so a real server counts.
  const reached: string[] = [];
  let connections = 0;
  const server = createServer((request, response) => {
    reached.push(request.url ?? '');
    response.end();
  });
  server.on('connection', () => connections++);
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  const at = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
  try {
    await open(
      page,
      'hostile.html',
      `<link rel=preconnect href="${at}"><link rel=prefetch href="${at}/p"><link rel=stylesheet href="${at}/s.css">
<html><body onload="parent.document.title='owned'"><script src="${at}/x.js"></script><script>top.document.title='owned'</script>
<style>@import "${at}/i.css"; p{background:url(${at}/bg.png)}</style><img src="${at}/a.png" srcset="${at}/b.png 2x">
<img srcset="${at}/c.png 1x"><picture><source srcset="${at}/d.png"><img alt="<" src="&#104;ttp:${at.slice(5)}/g.png"></picture>
<iframe src="${at}/f"></iframe><object data="${at}/o"></object><embed src="${at}/e"><video src="${at}/v" poster="${at}/poster"></video>
<svg><image href="${at}/svg.png"/></svg><a href="${at}/ping" ping="${at}/ping">link</a>
<form action="${at}/form"><button>Send</button></form><p>Read me</p></body></html>`,
    );
    const frame = page.frameLocator('iframe');
    await expect(frame.getByText('Read me')).toBeVisible();
    await frame.getByRole('button', { name: 'Send' }).click();
    await page.waitForTimeout(500);
    expect({ reached, connections }).toEqual({ reached: [], connections: 0 });
    expect(await page.title()).not.toBe('owned');

    await page.getByRole('button', { name: 'Load them' }).click();
    await expect.poll(() => reached).toContain('/a.png');
    expect(reached).not.toContain('/x.js');
    expect(reached).not.toContain('/f');
  } finally {
    server.closeAllConnections();
    server.close();
  }
});
