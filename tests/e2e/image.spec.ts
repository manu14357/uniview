import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { expect, test, type Page } from '@playwright/test';

const OPENED = { timeout: 45_000 };

async function open(page: Page, name: string, data: Uint8Array | string) {
  await page.locator('input[type=file]').setInputFiles({ name, mimeType: '', buffer: Buffer.from(data as string) });
  await expect(page.locator('.info, .uv-problem').first()).toBeVisible(OPENED);
}

/**
 * A TIFF file of gray pages. Each page is white with a dark square of 8 pixels
 * in its upper left corner, and a thin line through its middle.
 */
function tiff(pages: { width: number; height: number; tags?: [number, number][]; missingRows?: number }[]): Buffer {
  const parts: Buffer[] = [Buffer.from([73, 73, 42, 0, 0, 0, 0, 0])];
  let length = 8;
  const directories: { at: number; buffer: Buffer }[] = [];
  for (const { width, height, tags = [], missingRows = 0 } of pages) {
    const data = Buffer.alloc(width * height, 255);
    for (let y = 0; y < 8; y++) data.fill(30, y * width, y * width + 8);
    data.fill(0, (height >> 1) * width, ((height >> 1) + 1) * width);
    const pixels = data.subarray(0, width * (height - missingRows));
    const all = [[256, width], [257, height], [258, 8], [259, 1], [262, 1], [273, length], [279, pixels.length], ...tags];
    all.sort((a, b) => a[0] - b[0]);
    const directory = Buffer.alloc(2 + all.length * 12 + 4);
    directory.writeUInt16LE(all.length, 0);
    all.forEach(([tag, value], i) => {
      directory.writeUInt16LE(tag, 2 + i * 12);
      directory.writeUInt16LE(4, 4 + i * 12);
      directory.writeUInt32LE(1, 6 + i * 12);
      directory.writeUInt32LE(value, 10 + i * 12);
    });
    directories.push({ at: length + pixels.length, buffer: directory });
    parts.push(pixels, directory);
    length += pixels.length + directory.length;
  }
  parts[0].writeUInt32LE(directories[0].at, 4);
  directories.slice(0, -1).forEach(({ buffer }, i) => buffer.writeUInt32LE(directories[i + 1].at, buffer.length - 4));
  return Buffer.concat(parts);
}

const canvasSize = (page: Page, index: number) =>
  page.locator('.uv-image-sheet canvas').nth(index).evaluate((canvas: HTMLCanvasElement) => [canvas.width, canvas.height]);

test('shows the pages of a TIFF file', async ({ page }) => {
  await page.goto('./');
  await open(page, 'scan.tif', tiff([{ width: 300, height: 200 }, { width: 120, height: 90, tags: [[274, 6]] }]));
  await expect(page.locator('.uv-image-info')).toHaveText('300 × 200 px');
  expect(await canvasSize(page, 0)).toEqual([300, 200]);
  await page.getByRole('button', { name: /next/i }).click();
  await expect(page.locator('.uv-image-info')).toHaveText('90 × 120 px'); // stored lying on its side
  expect(await canvasSize(page, 0)).toEqual([90, 120]);
});

test('moves over a zoomed picture with the arrow keys', async ({ page }) => {
  await page.goto('./');
  await open(page, 'scan.tif', tiff([{ width: 300, height: 200 }]));
  const sheet = page.locator('.uv-image-sheet');
  const place = async () => (await sheet.boundingBox())!;
  const fitted = await place();
  await page.locator('.uv-image').focus();
  await page.keyboard.press('ArrowRight');
  expect(await place()).toEqual(fitted); // all of it can be seen
  await page.keyboard.press('+');
  const zoomed = await place();
  expect(zoomed.width).toBeGreaterThan(fitted.width);
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('ArrowDown');
  await expect.poll(async () => Math.round(zoomed.x - (await place()).x)).toBe(60);
  expect(Math.round(zoomed.y - (await place()).y)).toBe(60);
});

test('draws a large scan smaller first, and sharp where one looks closer', async ({ page }) => {
  await page.goto('./');
  await open(page, 'plot.tif', tiff([{ width: 6000, height: 4000 }]));
  expect(await canvasSize(page, 0)).toEqual([3000, 2000]);
  const detail = page.locator('.uv-image-sheet canvas').nth(1);
  await expect(detail).toBeHidden();
  const view = (await page.locator('.uv-image').boundingBox())!;
  await page.mouse.dblclick(view.x + view.width / 2, view.y + view.height / 2); // 200 %
  await expect(detail).toBeVisible();
  // Screen and picture have the same pixels where the line is: one row of black, white beside it.
  const rows = await detail.evaluate((canvas: HTMLCanvasElement) => {
    const { data } = canvas.getContext('2d')!.getImageData(10, 0, 1, canvas.height);
    return Array.from({ length: canvas.height }, (_, y) => data[y * 4]).filter((gray) => gray < 250);
  });
  expect(rows).toEqual([0]);
});

test('says when a part of a scan is missing, and shows the rest', async ({ page }) => {
  await page.goto('./');
  await open(page, 'cut.tif', tiff([{ width: 100, height: 100, missingRows: 40 }]));
  await expect(page.locator('.uv-image-problem')).toContainText('damaged');
  await open(page, 'broken.tif', 'II*\0nothing');
  await expect(page.locator('.uv-problem')).toContainText('damaged');
});

test('goes by the content when the name is wrong', async ({ page }) => {
  await page.goto('./');
  await open(page, 'scan.jpg', tiff([{ width: 30, height: 20 }]));
  await expect(page.locator('.uv-image-info')).toHaveText('30 × 20 px');
  const bitmap = await page.evaluate(() => {
    const canvas = document.createElement('canvas');
    canvas.width = canvas.height = 7;
    return canvas.toDataURL('image/png').split(',')[1];
  });
  await open(page, 'photo.tif', Buffer.from(bitmap, 'base64'));
  await expect(page.locator('.uv-image-info')).toHaveText('7 × 7 px');
  await open(page, 'photo.svg', Buffer.from(bitmap, 'base64'));
  await expect(page.locator('.uv-image-info')).toHaveText('7 × 7 px');
  for (const name of ['drawing.png', 'drawing.tif']) {
    await open(page, name, '<svg xmlns="http://www.w3.org/2000/svg" width="11" height="12"/>');
    await expect(page.locator('.uv-image-info')).toHaveText('11 × 12 px');
  }
});

test('turns a photo as its camera was held', async ({ page }) => {
  await page.goto('./');
  const jpeg = await page.evaluate(() => {
    const canvas = document.createElement('canvas');
    canvas.width = 40;
    canvas.height = 20;
    return canvas.toDataURL('image/jpeg').split(',')[1];
  });
  // An Exif segment with the orientation 6, right after the start.
  const exif = Buffer.from('ffe1001e45786966000049492a00080000000100120103000100000006000000', 'hex');
  const photo = Buffer.from(jpeg, 'base64');
  await open(page, 'photo.jpg', Buffer.concat([photo.subarray(0, 2), exif, photo.subarray(2)]));
  await expect(page.locator('.uv-image-info')).toHaveText('20 × 40 px');
});

test('shows an SVG at the size of its drawing, without running it', async ({ page }) => {
  const outside: string[] = [];
  page.on('request', (request) => {
    if (request.url().includes('tracker.example')) outside.push(request.url());
  });
  await page.goto('./');
  await open(
    page,
    'logo.svg',
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 640 320" onload="document.title='owned'">
      <script>parent.document.title='owned'; fetch('https://tracker.example/a')</script>
      <image href="https://tracker.example/b.png" width="9" height="9"/><circle cx="320" cy="160" r="150"/></svg>`,
  );
  await expect(page.locator('.uv-image-info')).toHaveText('640 × 320 px');
  // Enlarged by its size, not as a picture: edges stay sharp.
  await page.getByRole('button', { name: /zoom in/i }).click();
  await expect(page.locator('.uv-image-sheet')).toHaveAttribute('style', /scale\(1\)/);
  expect(await page.title()).not.toBe('owned');
  expect(outside).toEqual([]);
});

test('makes no connection for an SVG that asks for other files', async ({ page }) => {
  let connections = 0;
  const server = createServer((_, response) => void response.end());
  server.on('connection', () => connections++);
  await new Promise<void>((ready) => server.listen(0, '127.0.0.1', ready));
  const origin = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
  await page.goto('./');
  await open(
    page,
    'hostile.svg',
    `<?xml-stylesheet href="${origin}/a.css"?><!DOCTYPE svg SYSTEM "${origin}/b.dtd">
    <svg xmlns="http://www.w3.org/2000/svg" width="90" height="80"><style>@import url(${origin}/c.css);
      @font-face { font-family: f; src: url(${origin}/d.woff) } rect { fill: url(${origin}/e.svg#a) }</style>
      <script href="${origin}/f.js"/><image href="${origin}/g.png" width="9" height="9"/><use href="${origin}/h.svg#a"/>
      <foreignObject width="90" height="80"><body xmlns="http://www.w3.org/1999/xhtml"><iframe src="${origin}/i"/>
      <img src="${origin}/j.png" onerror="parent.document.title='owned'"/></body></foreignObject>
      <text font-family="f">text</text><rect width="5" height="5"/></svg>`,
  );
  await expect(page.locator('.uv-image-info')).toHaveText('90 × 80 px');
  await page.locator('.uv-image').screenshot(); // everything it would load for the picture is asked for by now
  server.closeAllConnections();
  server.close();
  expect(connections).toBe(0);
  expect(await page.title()).not.toBe('owned');
});

/** A GIF of 2 × 2 pixels that shows one colour after the other for 0.3 s each, for ever. */
function blinking(): Buffer {
  const frame = (code: number) => [0x21, 0xf9, 4, 4, 30, 0, 0, 0, 0x2c, 0, 0, 0, 0, 2, 0, 2, 0, 0, 2, 3, ...LZW[code], 0];
  // Clear, colour, colour, clear, colour, colour, end: three bits each.
  const LZW = [0, 1].map((colour) => {
    const bits = [4, colour, colour, 4, colour, colour, 5].reduce((all, code, i) => all | (code << (3 * i)), 0);
    return [bits & 255, (bits >> 8) & 255, bits >> 16];
  });
  return Buffer.from([
    ...[0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 2, 0, 2, 0, 0xf0, 0, 0, 255, 0, 0, 0, 0, 255],
    ...[0x21, 0xff, 11, ...Buffer.from('NETSCAPE2.0'), 3, 1, 0, 0, 0],
    ...frame(0),
    ...frame(1),
    0x3b,
  ]);
}

test('plays an animated picture', async ({ page }) => {
  await page.goto('./');
  await open(page, 'blinking.gif', blinking());
  await expect(page.locator('.uv-image-info')).toHaveText('2 × 2 px');
  const picture = page.locator('.uv-image-sheet img');
  const looks = new Set<string>();
  // Not at a steady pace: on a slow machine that could meet the same colour each time.
  await expect
    .poll(async () => looks.add((await picture.screenshot()).toString('base64')).size, {
      intervals: [70, 170, 290, 110, 230],
      timeout: 20_000,
    })
    .toBeGreaterThan(1);
});

test('fits a picture that is longer than any window', async ({ page }) => {
  await page.goto('./');
  await open(page, 'plan.svg', '<svg xmlns="http://www.w3.org/2000/svg" width="900000" height="100000"/>');
  const [picture, view] = [await page.locator('.uv-image-sheet').boundingBox(), await page.locator('.uv-image').boundingBox()];
  expect(picture!.width).toBeLessThan(view!.width);
  expect(picture!.width).toBeGreaterThan(view!.width * 0.9);
});

test('says what is wrong with a damaged picture', async ({ page }) => {
  await page.goto('./');
  await open(page, 'broken.png', '\x89PNG\r\n\x1a\nbroken');
  await expect(page.locator('.uv-problem')).toContainText('PNG image is damaged');
});
