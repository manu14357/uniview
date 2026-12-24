import { expect, test } from '@playwright/test';
import { drawsInWorkers, NO_CANVAS } from './browser';

const SAMPLES = [
  'floor-plan.dwg',
  'floor-plan.dxf',
  'plate.slddrw',
  'bracket.idw',
  'product-brief.pdf',
  'kickoff-notes.docx',
  'garden-plan.doc',
  'harvest-fair.rtf',
  'project-review.pptx',
  'site-survey.ppt',
  'site-report.eml',
  'sales-report.xlsx',
  'orders.csv',
  'orders.json',
  'pattern.png',
  'logo.svg',
  'controller.log',
  'README.md',
];

for (const sample of SAMPLES) {
  test(`opens ${sample}`, async ({ page }) => {
    const errors: string[] = [];
    page.on('console', (message) => {
      if (message.type() === 'error') errors.push(message.text());
    });
    page.on('pageerror', (error) => errors.push(error.message));

    await page.goto(`./?file=${sample}`);
    test.skip(sample.endsWith('.rtf') && !(await drawsInWorkers(page)), NO_CANVAS);
    await expect(page.locator('.info, .uv-problem').first()).toBeVisible({ timeout: 45_000 });
    await expect(page.locator('.uv-problem')).toHaveCount(0);
    await expect(page.locator('.info')).toContainText(sample.split('.').pop()!.toUpperCase());
    expect(errors).toEqual([]);
  });
}

test('reports formats it cannot show', async ({ page }) => {
  await page.goto('./');
  await page.setInputFiles('input[type=file]', {
    name: 'drawing.idw',
    mimeType: '',
    buffer: Buffer.from([0xd0, 0xcf, 0x11, 0xe0]),
  });
  await expect(page.locator('.uv-problem')).toContainText(/Inventor/);
});

// The build drops the stylesheet import in src/index.ts, as nothing marks that
// module as having side effects; the demo has to import it itself.
test('ships the viewer styles', async ({ page }) => {
  await page.goto('./?file=floor-plan.dwg');
  await expect(page.locator('.uv-toolbar')).toHaveCSS('display', 'flex');
});

// A url() inside a CSS variable is read from the stylesheet's folder in some
// browsers, so a relative logo address pointed at assets/logos/ on the site.
test('shows the format logos by full address', async ({ page }) => {
  const failed: string[] = [];
  page.on('response', (response) => {
    if (response.url().includes('/logos/') && !response.ok()) failed.push(`${response.status()} ${response.url()}`);
  });
  await page.goto('./');
  const logo = page.locator('.logo').first();
  await expect(logo).toBeVisible();
  expect(await logo.evaluate((element) => getComputedStyle(element).getPropertyValue('--logo'))).toMatch(/^url\("?https?:\/\//);
  expect(failed).toEqual([]);
});

// A picked drawing is read by the worker before the page has loaded it. These
// files are picked while the page still prepares for other formats, which can
// take seconds without a GPU.
const OPENED = { timeout: 45_000 };

test('opens picked drawings one after the other', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto('./');
  const input = page.locator('input[type=file]');
  for (const name of ['floor-plan.dwg', 'floor-plan.dxf', 'floor-plan.dwg']) {
    await input.setInputFiles(`demo/public/samples/${name}`);
    await expect(page.locator('.info')).toContainText(name.split('.').pop()!.toUpperCase(), OPENED);
    await expect(page.locator('.uv-problem')).toHaveCount(0);
  }
  expect(errors).toEqual([]);
});

test('says so when a picked drawing is damaged, and opens the next one', async ({ page }) => {
  await page.goto('./');
  const input = page.locator('input[type=file]');
  await input.setInputFiles({ name: 'damaged.dwg', mimeType: '', buffer: Buffer.from('AC1032 and nothing else') });
  await expect(page.locator('.uv-problem')).toBeVisible(OPENED);
  await input.setInputFiles('demo/public/samples/floor-plan.dwg');
  await expect(page.locator('.info')).toContainText('DWG', OPENED);
  await expect(page.locator('.uv-problem')).toHaveCount(0);
});

// Chrome and Edge open files through showOpenFilePicker; a handle from the
// browser's own storage stands in for the file the user picks.
test('opens a file from the open button', async ({ page, browserName }) => {
  test.skip(browserName !== 'chromium', 'Only Chrome and Edge have this file window.');
  await page.goto('./');
  await page.evaluate(async () => {
    const root = await navigator.storage.getDirectory();
    const handle = await root.getFileHandle('notes.md', { create: true });
    const writable = await handle.createWritable();
    await writable.write('# Picked\n');
    await writable.close();
    const picker = window as unknown as { showOpenFilePicker: (options: object) => Promise<unknown>; refused?: string };
    const real = picker.showOpenFilePicker.bind(window);
    picker.showOpenFilePicker = (options) => {
      // The browser checks the file types before it shows the window, which is closed here at once.
      real(options).catch((error: Error) => (picker.refused = error.name));
      return Promise.resolve([handle]);
    };
  });
  await page.getByRole('button', { name: /Open your own file/ }).first().click();
  await expect(page.locator('.info')).toContainText('MD');
  await expect.poll(() => page.evaluate(() => (window as { refused?: string }).refused)).toBe('AbortError');
});
