import { readFileSync } from 'node:fs';
import { expect, test, type Page } from '@playwright/test';
import JSZip from 'jszip';

const OPENED = { timeout: 45_000 };
const DECK = 'demo/public/samples/project-review.pptx';

/** How many different colours a part of the first slide has. */
const colors = (page: Page) =>
  page.locator('.uv-page canvas').first().evaluate((canvas: HTMLCanvasElement) => {
    const { data } = canvas.getContext('2d')!.getImageData(0, 0, canvas.width, canvas.height);
    const seen = new Set<number>();
    for (let i = 0; i < data.length; i += 404) seen.add((data[i] << 16) | (data[i + 1] << 8) | data[i + 2]);
    return seen.size;
  });

test('shows slides with text to select, links and pages', async ({ page }) => {
  const problems: string[] = [];
  page.on('pageerror', (error) => problems.push(error.message));
  page.on('request', (request) => {
    if (/^https?:/.test(request.url()) && !/\/\/localhost[:/]/.test(request.url())) problems.push(request.url());
  });
  await page.goto('./?file=project-review.pptx');
  await expect(page.locator('.info')).toContainText('PPTX', OPENED);
  await expect.poll(() => colors(page)).toBeGreaterThan(50);
  await expect(page.locator('.uv-page-text').first()).toContainText('Controls upgrade');

  const number = page.getByRole('group', { name: 'Slide navigation' }).getByRole('textbox');
  await expect(number).toBeInViewport({ ratio: 1 });
  await expect(number).toHaveValue('1');

  await page.locator('.uv-pages').focus();
  await page.keyboard.press('PageDown');
  const link = page.getByRole('link').filter({ hasText: /project page|github/i }).or(page.locator('.uv-page-links a')).first();
  await expect(link).toHaveAttribute('href', 'https://github.com/manu14357/uniview');
  await expect(link).toHaveAttribute('rel', /noopener/);
  await expect(page.getByLabel('Slide 2', { exact: true }).first()).toBeVisible();
  expect(problems).toEqual([]);
});

test('opens a presentation whatever it is called', async ({ page }) => {
  await page.goto('./');
  const buffer = readFileSync(DECK);
  for (const name of ['presentation', 'deck.docx', 'deck.ppsx', 'deck.zip']) {
    await page.locator('input[type=file]').setInputFiles({ name, mimeType: '', buffer });
    await expect(page.locator('.info')).toContainText(/PPTX|PPSX/, OPENED);
    await expect(page.getByRole('group', { name: 'Slide 1', exact: true })).toBeVisible();
    await expect(page.locator('.error-text')).toHaveCount(0);
  }
});

test('shows slides of PowerPoint 97 to 2003, whatever the file is called', async ({ page }) => {
  await page.goto('./?file=site-survey.ppt');
  await expect(page.locator('.info')).toContainText('PPT', OPENED);
  await expect(page.locator('.uv-page-text').first()).toContainText('Site survey');
  await expect.poll(() => colors(page)).toBeGreaterThan(20);
  await page.locator('.uv-pages').focus();
  await page.keyboard.press('PageDown');
  await expect(page.locator('.uv-page-links a').first()).toHaveAttribute('href', 'https://github.com/manu14357/uniview');

  const buffer = readFileSync('demo/public/samples/site-survey.ppt');
  for (const name of ['download', 'deck.pps', 'deck.pptx', 'deck.xls']) {
    await page.locator('input[type=file]').setInputFiles({ name, mimeType: '', buffer });
    await expect(page.locator('.info')).toContainText(/PPT|PPS/, OPENED);
    await expect(page.locator('.uv-page-text').first()).toContainText('Site survey');
    await expect(page.locator('.error-text')).toHaveCount(0);
  }
});

/** A TIFF picture of one colour, without compression. */
function tiff(width: number, height: number, color: [number, number, number]) {
  const tags = [
    [256, 3, 1, width],
    [257, 3, 1, height],
    [258, 3, 1, 8],
    [259, 3, 1, 1],
    [262, 3, 1, 2],
    [273, 4, 1, 8],
    [277, 3, 1, 3],
    [278, 3, 1, height],
    [279, 4, 1, width * height * 3],
  ];
  const pixels = Buffer.alloc(width * height * 3, Buffer.from(color));
  const head = Buffer.from([0x49, 0x49, 42, 0, 0, 0, 0, 0]);
  head.writeUInt32LE(8 + pixels.length, 4);
  const list = Buffer.alloc(2 + tags.length * 12 + 4);
  list.writeUInt16LE(tags.length, 0);
  tags.forEach(([tag, type, count, value], i) => {
    list.writeUInt16LE(tag, 2 + i * 12);
    list.writeUInt16LE(type, 4 + i * 12);
    list.writeUInt32LE(count, 6 + i * 12);
    list.writeUInt32LE(value, 10 + i * 12);
  });
  return Buffer.concat([head, pixels, list]);
}

test('shows TIFF pictures, which browsers do not know', async ({ page }) => {
  const deck = await JSZip.loadAsync(readFileSync(DECK));
  deck.file('ppt/media/image3.png', tiff(40, 30, [255, 0, 254]));
  await page.goto('./');
  const buffer = await deck.generateAsync({ type: 'nodebuffer' });
  await page.locator('input[type=file]').setInputFiles({ name: 'scan.pptx', mimeType: '', buffer });
  await expect(page.getByRole('group', { name: 'Slide 1', exact: true })).toBeVisible(OPENED);
  const number = page.getByRole('group', { name: 'Slide navigation' }).getByRole('textbox');
  await number.fill('5');
  await number.press('Enter');
  const slide = page.getByRole('group', { name: 'Slide 5', exact: true }).locator('canvas');
  await expect
    .poll(() =>
      slide.evaluate((canvas: HTMLCanvasElement) => {
        const { data } = canvas.getContext('2d')!.getImageData(0, 0, canvas.width, canvas.height);
        let count = 0;
        for (let i = 0; i < data.length; i += 4) if (data[i] === 255 && !data[i + 1] && data[i + 2] === 254) count++;
        return count;
      }),
    )
    .toBeGreaterThan(1000);
});

test('says what is wrong with a damaged file, and opens the next one', async ({ page }) => {
  await page.goto('./');
  const input = page.locator('input[type=file]');
  await input.setInputFiles({ name: 'empty.pptx', mimeType: '', buffer: Buffer.alloc(0) });
  await expect(page.locator('.error-text')).toBeVisible(OPENED);
  await input.setInputFiles({ name: 'half.pptx', mimeType: '', buffer: readFileSync(DECK).subarray(0, 9000) });
  await expect(page.locator('.error-text')).toBeVisible(OPENED);
  await input.setInputFiles(DECK);
  await expect(page.locator('.info')).toContainText('PPTX', OPENED);
  await expect(page.locator('.error-text')).toHaveCount(0);
});

test('survives files picked faster than they open', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto('./');
  const buffer = readFileSync(DECK);
  for (let i = 0; i < 8; i++) {
    await page.locator('input[type=file]').setInputFiles({ name: `deck-${i}.pptx`, mimeType: '', buffer });
  }
  await expect(page.locator('.info')).toContainText('PPTX', OPENED);
  await expect(page.locator('.uv-page-text').first()).toContainText('Controls upgrade');
  expect(errors).toEqual([]);
});
