import { readFileSync } from 'node:fs';
import { expect, test, type Page } from '@playwright/test';
import { drawsInWorkers, NO_CANVAS } from './browser';

const OPENED = { timeout: 45_000 };

/** A file with the given objects, the first one being the catalog. */
function pdf(objects: string[]): Buffer {
  let file = '%PDF-1.7\n';
  const offsets = objects.map((object, i) => {
    const offset = file.length;
    file += `${i + 1} 0 obj\n${object}\nendobj\n`;
    return offset;
  });
  const entries = offsets.map((offset) => `${String(offset).padStart(10, '0')} 00000 n \n`).join('');
  const size = objects.length + 1;
  const trailer = `trailer\n<< /Size ${size} /Root 1 0 R >>\nstartxref\n${file.length}\n%%EOF`;
  return Buffer.from(`${file}xref\n0 ${size}\n0000000000 65535 f \n${entries}${trailer}`, 'latin1');
}

/** Pages of A4 size that say their number. Page 1 has a link to the last one and one to a website. The last can have entries of its own. */
function numbered(count: number, lastPage = ''): Buffer {
  const kids = Array.from({ length: count }, (_, i) => `${4 + 2 * i} 0 R`).join(' ');
  const link = (top: number, action: string) =>
    `<< /Type /Annot /Subtype /Link /Rect [40 ${top - 30} 240 ${top}] ${action} >>`;
  const links = `/Annots [${link(700, `/Dest [${2 + 2 * count} 0 R /XYZ 0 800 null]`)} ${link(600, '/A << /S /URI /URI (https://example.com/a) >>')} ${link(500, '/A << /S /URI /URI (javascript:alert\\(1\\)) >>')}]`;
  const pages = Array.from({ length: count }, (_, i) => {
    const content = `BT /F1 24 Tf 60 780 Td (This is page ${i + 1}) Tj ET 1 0 0 rg 40 40 200 100 re f`;
    return [
      `<< /Type /Page /Parent 2 0 R /Contents ${5 + 2 * i} 0 R ${i === 0 ? links : ''} ${i === count - 1 ? lastPage : ''} >>`,
      `<< /Length ${content.length} >>\nstream\n${content}\nendstream`,
    ];
  });
  return pdf([
    `<< /Type /Catalog /Pages 2 0 R >>`,
    `<< /Type /Pages /Count ${count} /Kids [${kids}] /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> >>`,
    '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>',
    ...pages.flat(),
  ]);
}

async function open(page: Page, name: string, buffer: Buffer) {
  await page.goto('./');
  await page.setInputFiles('input[type=file]', { name, mimeType: 'application/pdf', buffer });
}

/** The colour in the middle of a box of the page, as the canvas has it. */
function colour(page: Page, number: number, x: number, y: number) {
  return page
    .locator(`.uv-page[data-page-number="${number}"] canvas.uv-page-canvas`)
    .first()
    .evaluate(
      (canvas: HTMLCanvasElement, [x, y]) => [
        ...canvas.getContext('2d')!.getImageData(canvas.width * x, canvas.height * y, 1, 1).data,
      ],
      [x, y],
    );
}

test('shows a document, its text, and follows its links', async ({ page }) => {
  const errors: string[] = [];
  page.on('console', (message) => message.type() === 'error' && errors.push(message.text()));
  page.on('pageerror', (error) => errors.push(error.message));
  await open(page, 'numbered.pdf', numbered(30));
  await expect(page.locator('.info')).toContainText('PDF', OPENED);
  await expect(page.locator('.info')).toContainText('30');
  expect(await colour(page, 1, 0.2, 0.9)).toEqual([255, 0, 0, 255]);
  expect(await colour(page, 1, 0.8, 0.5)).toEqual([255, 255, 255, 255]);
  await expect(page.locator('.uv-page[data-page-number="1"]')).toContainText('This is page 1');

  const links = page.locator('.uv-page[data-page-number="1"] .uv-page-links a');
  await expect(links).toHaveCount(2); // the script is left out
  await expect(links.nth(1)).toHaveAttribute('href', 'https://example.com/a');
  await links.first().click();
  await expect(page.locator('.uv-page[data-page-number="30"]')).toContainText('This is page 30');
  expect(errors).toEqual([]);
});

test('copies the text that is selected', async ({ page }) => {
  await open(page, 'numbered.pdf', numbered(1));
  const line = page.locator('.uv-page').getByText('This is page 1');
  await expect(line).toBeAttached(OPENED);
  const box = (await line.boundingBox())!;
  await page.mouse.move(box.x + 1, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width - 1, box.y + box.height / 2, { steps: 5 });
  await page.mouse.up();
  expect(await page.evaluate(() => document.getSelection()!.toString().trim())).toBe('This is page 1');
});

test('asks for a password', async ({ page }) => {
  const file = readFileSync('src/renderers/pdf/pagerust/tests/pdfs/custom/password_aes256.pdf');
  await open(page, 'protected.pdf', file);
  const input = page.getByLabel(/password protected/);
  await expect(input).toBeFocused(OPENED);
  await input.fill('guess');
  await input.press('Enter');
  await expect(page.getByRole('alert')).toContainText('not correct');
  await input.fill('sécret');
  await input.press('Enter');
  await expect(page.locator('.uv-page')).toContainText('Protected page', OPENED);
  await expect(page.getByRole('alert')).toHaveCount(0);
});

test('opens a document of 10,000 pages without drawing them all', async ({ page }) => {
  await open(page, 'long.pdf', numbered(10_000));
  await expect(page.locator('.info')).toContainText(/10.?000/, OPENED);
  expect(await page.locator('.uv-page').count()).toBeLessThan(12);
  await page.locator('.uv-pages').evaluate((view) => (view.scrollTop = view.scrollHeight));
  await expect(page.locator('.uv-page[data-page-number="10000"]')).toContainText('This is page 10000', OPENED);
});

test('says what is wrong with a file, and opens the next one', async ({ page }) => {
  await open(page, 'damaged.pdf', Buffer.from('%PDF-1.7 and nothing else'));
  await expect(page.locator('.uv-problem')).toContainText('damaged', OPENED);
  await page.setInputFiles('input[type=file]', { name: 'good.pdf', mimeType: '', buffer: numbered(2) });
  await expect(page.locator('.uv-page').first()).toContainText('This is page 1', OPENED);
  await expect(page.locator('.uv-problem')).toHaveCount(0);
});

test('says that nothing is left of a file instead of showing blank pages', async ({ page }) => {
  const lost = '<< /Filter /FlateDecode /Length 23 >>\nstream\nthis is no deflate data\nendstream';
  const file = pdf([
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Count 1 /Kids [3 0 R] >>',
    '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R >>',
    lost,
  ]);
  await open(page, 'lost.pdf', file);
  await expect(page.locator('.uv-problem')).toContainText('damaged', OPENED);
});

test('draws a page of a roll that is longer than any canvas', async ({ page }) => {
  const content = '1 0 0 rg 0 0 10 14400 re f';
  const roll = pdf([
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Count 1 /Kids [3 0 R] >>',
    '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 10 14400] /Contents 4 0 R >>',
    `<< /Length ${content.length} >>\nstream\n${content}\nendstream`,
  ]);
  await open(page, 'roll.pdf', roll);
  await expect(page.locator('.info')).toBeVisible(OPENED);
  for (let i = 0; i < 12; i++) await page.getByRole('button', { name: 'Zoom in' }).click();
  await expect(page.locator('canvas.uv-page-part')).toHaveCount(1, OPENED);
  expect(await colour(page, 1, 0.5, 0.5)).toEqual([255, 0, 0, 255]);
  await expect(page.locator('.uv-page-failed')).toHaveCount(0);
});

test('reaches the last of thousands of pages at a high zoom', async ({ page }) => {
  await open(page, 'long.pdf', numbered(8000));
  await expect(page.locator('.info')).toContainText(/8.?000/, OPENED);
  for (let i = 0; i < 12; i++) await page.getByRole('button', { name: 'Zoom in' }).click();
  await page.getByRole('textbox', { name: 'Current page' }).fill('8000');
  await page.keyboard.press('Enter');
  await expect(page.locator('.uv-page[data-page-number="8000"]')).toContainText('This is page 8000', OPENED);
});

test('draws the part on screen sharply when zoomed in far', async ({ page }) => {
  await open(page, 'numbered.pdf', numbered(1));
  await expect(page.locator('.uv-page')).toContainText('This is page 1', OPENED);
  for (let i = 0; i < 12; i++) await page.getByRole('button', { name: 'Zoom in' }).click();
  const part = page.locator('canvas.uv-page-part');
  await expect(part).toHaveCount(1, OPENED);
  const pixels = await part.evaluate((canvas: HTMLCanvasElement) => canvas.width * canvas.height);
  expect(pixels).toBeLessThan(10_000_000);
});

test('starts in the middle of the first page when a later page is wider', async ({ page }) => {
  await page.setViewportSize({ width: 700, height: 800 });
  await open(page, 'mixed.pdf', numbered(3, '/MediaBox [0 0 2000 842]'));
  const first = page.locator('.uv-page[data-page-number="1"]');
  await expect(first).toContainText('This is page 1', OPENED);
  const fromMiddle = async () => {
    const [sheet, view] = [(await first.boundingBox())!, (await page.locator('.uv-pages').boundingBox())!];
    return Math.abs(sheet.x + sheet.width / 2 - (view.x + view.width / 2));
  };
  await expect.poll(fromMiddle, OPENED).toBeLessThan(12); // half a scrollbar
  await page.getByRole('button', { name: 'Zoom out' }).click();
  await expect.poll(fromMiddle).toBeLessThan(12);
  await page.setViewportSize({ width: 500, height: 700 });
  await expect.poll(fromMiddle).toBeLessThan(12);
});

test('draws Japanese text of a font that is not in the file', async ({ page }) => {
  const content = '1 0 0 rg BT /F1 200 Tf 100 400 Td <65E5672C> Tj ET';
  const file = pdf([
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Count 1 /Kids [3 0 R] >>',
    '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 800] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>',
    `<< /Length ${content.length} >>\nstream\n${content}\nendstream`,
    '<< /Type /Font /Subtype /Type0 /BaseFont /Ryumin-Light /Encoding /UniJIS-UTF16-H /DescendantFonts [6 0 R] >>',
    '<< /Type /Font /Subtype /CIDFontType0 /BaseFont /Ryumin-Light /DW 1000 /CIDSystemInfo << /Registry (Adobe) /Ordering (Japan1) /Supplement 6 >> >>',
  ]);
  await open(page, 'japanese.pdf', file);
  test.skip(!(await drawsInWorkers(page)), NO_CANVAS);
  await expect(page.locator('.uv-page')).toContainText('日本', OPENED);
  const red = await page.locator('canvas.uv-page-canvas').evaluate((canvas: HTMLCanvasElement) => {
    const [x, y, width, height] = [100 / 600, 200 / 800, 400 / 600, 230 / 800];
    const part = [canvas.width * x, canvas.height * y, canvas.width * width, canvas.height * height].map(Math.round);
    const [left, top, w, h] = part;
    const inside = (from: number, to: number) => {
      const pixels = canvas.getContext('2d')!.getImageData(left + from * w, top, (to - from) * w, h).data;
      let count = 0;
      for (let i = 0; i < pixels.length; i += 4) if (pixels[i] > 200 && pixels[i + 1] < 60) count++;
      return (count * 4) / pixels.length;
    };
    return [inside(0, 0.5), inside(0.5, 1)];
  });
  // Both characters are there, as strokes and not as full boxes.
  for (const part of red) {
    expect(part).toBeGreaterThan(0.03);
    expect(part).toBeLessThan(0.6);
  }
});
