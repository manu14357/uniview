import { readFileSync } from 'node:fs';
import { expect, test, type Page } from '@playwright/test';
import { warmUpFile } from '../../src/renderers/word/warmUp';

const OPENED = { timeout: 45_000 };

async function open(page: Page, name: string, buffer: Buffer) {
  await page.locator('input[type=file]').setInputFiles({ name, mimeType: '', buffer });
  await expect(page.locator('.info, .error-text').first()).toBeVisible(OPENED);
}

/** How many pixels of the first page are not white. */
const inkOf = (page: Page) =>
  page.locator('.uv-page canvas').first().evaluate((canvas: HTMLCanvasElement) => {
    const { data } = canvas.getContext('2d')!.getImageData(0, 0, canvas.width, canvas.height);
    let ink = 0;
    for (let i = 0; i < data.length; i += 4) if (data[i] + data[i + 1] + data[i + 2] < 600 && data[i + 3] > 0) ink++;
    return ink;
  });

test('shows a Word document whose text can be found and selected', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto('./?file=kickoff-notes.docx');
  await expect(page.locator('.info')).toBeVisible(OPENED);
  const text = page.locator('.uv-page-text').first();
  await expect(text).toContainText('Project kickoff notes');
  await expect(text).toContainText('Cut energy use for ventilation');
  expect(await inkOf(page)).toBeGreaterThan(2000);
  const selected = await text.evaluate((layer) => {
    getSelection()!.selectAllChildren(layer);
    return getSelection()!.toString();
  });
  expect(selected).toContain('Site survey');
  expect(errors).toEqual([]);
});

test('shows a document of Word 97 to 2003, whatever its name', async ({ page }) => {
  const bytes = readFileSync('demo/public/samples/garden-plan.doc');
  await page.goto('./');
  for (const name of ['plan.doc', 'plan.docx', 'plan.xls', 'plan']) {
    await open(page, name, bytes);
    const text = page.locator('.uv-page-text').first();
    await expect(text).toContainText('Community garden plan');
    await expect(text).toContainText('Tomatoes, basil');
  }
  await open(page, 'cut.doc', bytes.subarray(0, 2000));
  await expect(page.locator('.error-text').first()).toContainText(/damaged/i);
});

test('turns the pages of a Word document', async ({ page }) => {
  await page.goto('./');
  await open(page, 'pages.docm', Buffer.from(warmUpFile()));
  await expect(page.locator('.error-text')).toHaveCount(0);
  await expect(page.locator('.uv-page-text').first()).toContainText('Header');
  await page.locator('[aria-label="Word document"]').press('End');
  await expect(page.locator('.uv-toolbar input').first()).not.toHaveValue('1');
});

test('says what is wrong with a Word document, and opens the next one', async ({ page }) => {
  await page.goto('./');
  await open(page, 'cut.docx', Buffer.from(warmUpFile().slice(0, 300)));
  await expect(page.locator('.error-text').first()).toContainText(/damaged/i);
  await open(page, 'whole.docx', Buffer.from(warmUpFile()));
  await expect(page.locator('.uv-page-text').first()).toContainText('quick brown fox');
});
