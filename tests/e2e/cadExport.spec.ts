import { readFileSync } from 'node:fs';
import { expect, test } from '@playwright/test';
import { getDocument } from 'pdfjs-dist/legacy/build/pdf.mjs';

const text = (words: string, x: number, y: number, layer: string) => [
  ...['0', 'TEXT', '8', layer, '10', x, '20', y, '30', 0, '40', 5, '1', words],
];

const DRAWING = [
  ...['0', 'SECTION', '2', 'HEADER', '9', '$ACADVER', '1', 'AC1021', '0', 'ENDSEC'],
  ...['0', 'SECTION', '2', 'ENTITIES'],
  ...text('熱処理：真空焼き入れ', 0, 0, 'NOTES'),
  ...text('図面番号', 0, 20, 'HIDDEN'),
  ...['0', 'LINE', '8', '0', '10', 0, '20', -5, '30', 0, '11', 80, '21', -5, '31', 0],
  ...['0', 'ENDSEC', '0', 'EOF'],
].join('\n');

test('exports a drawing as a PDF whose text can be searched, without hidden layers', async ({ page }) => {
  await page.goto('./');
  await page.locator('input[type=file]').setInputFiles({ name: 'plan.dxf', mimeType: '', buffer: Buffer.from(DRAWING) });
  await expect(page.locator('.info, .error-text').first()).toBeVisible({ timeout: 45_000 });
  await page.getByRole('button', { name: 'Layers', exact: true }).click();
  await page.getByRole('complementary', { name: 'Layers' }).getByText('HIDDEN').click();

  const saved = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Export drawing' }).click();
  await page.getByRole('dialog', { name: 'Export drawing' }).getByRole('button', { name: /^PDF/ }).click();
  const download = await saved;
  expect(download.suggestedFilename()).toBe('plan.pdf');

  const document = await getDocument({ data: new Uint8Array(readFileSync(await download.path())), verbosity: 0 }).promise;
  expect(document.numPages).toBe(1);
  const sheet = await document.getPage(1);
  expect(sheet.view.map(Math.round)).toEqual([0, 0, 1191, 842]);
  const { items } = await sheet.getTextContent();
  const words = items.map((item) => ('str' in item ? item.str : '')).join('');
  expect(words).toContain('熱処理：真空焼き入れ');
  expect(words).not.toContain('図面番号');
});
