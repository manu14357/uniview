import { expect, test, type Page } from '@playwright/test';
import { sparklineWorkbook } from '../unit/sparklineWorkbook';
import { protectedXls } from '../unit/protectedSheet';

const OPENED = { timeout: 45_000 };

async function open(page: Page, name: string, content: string) {
  await page.locator('input[type=file]').setInputFiles({ name, mimeType: '', buffer: Buffer.from(content) });
  await expect(page.locator('.info, .uv-problem').first()).toBeVisible(OPENED);
}

/** Click a cell of the usual size, counted from 0, in a sheet without frozen parts. */
const cell = (x: number, y: number) => ({ position: { x, y } });

test('selects, shows and copies cells', async ({ page }) => {
  // Some browsers use the clipboard of the computer, where people copy things meanwhile.
  await page.addInitScript(() => {
    const write = async ([item]: ClipboardItem[]) => {
      document.title = await (await item.getType('text/plain')).text();
    };
    Object.defineProperty(navigator, 'clipboard', { value: { write } });
  });
  await page.goto('./?file=sales-report.xlsx');
  const grid = page.getByRole('grid');
  await expect(grid).toHaveAttribute('aria-rowcount', '481', OPENED);

  await grid.click(cell(80, 35)); // A1
  await expect(page.locator('.uv-sheet-address')).toHaveText('A1');
  await expect(page.locator('.uv-sheet-value')).toHaveText('Order');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Shift+ArrowRight');
  await expect(page.locator('.uv-sheet-address')).toHaveText('A2:B2');
  // A screen reader hears the active cell.
  await expect(page.getByRole('gridcell')).toHaveText('SO-10001, A2');
  await page.keyboard.press('Control+c');
  await expect(page).toHaveTitle('SO-10001 2026-01-01'); // a title has no tabs

  await page.keyboard.press('Control+End');
  await expect(page.locator('.uv-sheet-address')).toHaveText('G481');
  await expect.poll(() => grid.evaluate((element) => element.scrollTop)).toBeGreaterThan(5000);
});

test('switches sheets by tab, toolbar and keys', async ({ page }) => {
  await page.goto('./?file=sales-report.xlsx');
  const tab = (name: string) => page.getByRole('tab', { name });
  await expect(tab('Orders')).toHaveAttribute('aria-selected', 'true', OPENED);
  await tab('Summary').click();
  await expect(tab('Summary')).toHaveAttribute('aria-selected', 'true');
  await page.getByRole('button', { name: 'Next sheet' }).click();
  await expect(tab('Products')).toHaveAttribute('aria-selected', 'true');
  await expect(page.getByLabel('Current sheet')).toHaveValue('3');
  await page.getByLabel('Current sheet').fill('1');
  await page.getByLabel('Current sheet').press('Enter');
  await expect(tab('Orders')).toHaveAttribute('aria-selected', 'true');
});

test('zooms, and keeps the canvas as sharp as the screen', async ({ page }) => {
  await page.goto('./?file=sales-report.xlsx');
  const canvas = page.locator('.uv-grid-canvas');
  await expect(canvas).toBeVisible(OPENED);
  await page.getByRole('button', { name: 'Zoom in' }).click();
  await expect(page.locator('.uv-zoom-readout')).toHaveText('115%');
  const sharp = () => canvas.evaluate((c: HTMLCanvasElement) => Math.abs(c.width - c.clientWidth * devicePixelRatio) < 2);
  expect(await sharp()).toBe(true);
});

test('shows the start of a large file before all of it is read', async ({ page }) => {
  await page.goto('./');
  const rows = Array.from({ length: 300_000 }, (_, i) => `${i},name ${i},${i * 1.5}`);
  await open(page, 'large.csv', `id,name,amount\n${rows.join('\n')}\n`);
  await expect(page.locator('.uv-sheet-size')).toHaveText('300,001 rows × 3 columns', { timeout: 20_000 });
  await page.getByRole('grid').click(cell(80, 35));
  await page.keyboard.press('Control+End');
  await expect(page.locator('.uv-sheet-value')).toHaveText('449998.5');
});

test('says why a file cannot be shown, and opens the next one', async ({ page }) => {
  await page.goto('./');
  await open(page, 'empty.csv', '');
  await expect(page.locator('.uv-problem')).toContainText('empty');
  await open(page, 'broken.xlsx', 'PK\u0003\u0004 nothing');
  await expect(page.locator('.uv-problem')).toContainText('damaged');
  await open(page, 'good.csv', 'a;b\n1;2\n');
  await expect(page.locator('.uv-sheet-size')).toHaveText('2 rows × 2 columns');
});

test('shows a web page saved as .xls, without running or loading anything of it', async ({ page }) => {
  await page.goto('./');
  const elsewhere: string[] = [];
  page.on('request', (request) => {
    if (request.url().includes('elsewhere.example')) elsewhere.push(request.url());
  });
  await open(
    page,
    'export.xls',
    `<html><head><link rel="stylesheet" href="https://elsewhere.example/a.css"><script src="https://elsewhere.example/a.js"></script>
    <script>window.ran = true</script><style>td { background: url(https://elsewhere.example/b.png) }</style></head>
    <body onload="window.ran = true"><table><tr><th>Name<th>Count</tr><tr><td>Bolts<img src="https://elsewhere.example/c.png" onerror="window.ran = true"><td>1,200</tr>
    </table><iframe src="https://elsewhere.example/d.html"></iframe></body></html>`,
  );
  await expect(page.locator('.uv-sheet-size')).toHaveText('2 rows × 2 columns');
  await page.getByRole('grid').click(cell(80, 55));
  await expect(page.locator('.uv-sheet-value')).toHaveText('Bolts');
  expect(await page.evaluate(() => 'ran' in window)).toBe(false);
  expect(elsewhere).toEqual([]);
});

test('goes on with a workbook whose engine was replaced while nobody used it', async ({ page }) => {
  await page.addInitScript(() => {
    const workers: Worker[] = [];
    const Original = window.Worker;
    window.Worker = class extends Original {
      constructor(url: string | URL, options?: WorkerOptions) {
        super(url, options);
        if (options?.name === 'uniview-sheet') workers.push(this);
      }
    };
    Object.assign(window, { sheetWorkers: workers });
  });
  await page.goto('./?file=sales-report.xlsx');
  const grid = page.getByRole('grid');
  await expect(grid).toHaveAttribute('aria-rowcount', '481', OPENED);
  await page.evaluate(() => {
    const { sheetWorkers } = window as unknown as { sheetWorkers: Worker[] };
    sheetWorkers.at(-1)!.dispatchEvent(new ErrorEvent('error', { message: 'The engine stopped.' }));
  });
  await page.getByRole('tab', { name: 'Products' }).click();
  await expect(page.getByRole('tab', { name: 'Products' })).toHaveAttribute('aria-selected', 'true');
  // The sheet is on its way; a click before it is there selects a cell of the old one.
  const shows = async (y: number, text: RegExp) =>
    expect(async () => {
      await grid.click(cell(80, y));
      await expect(page.locator('.uv-sheet-value')).toHaveText(text, { timeout: 500 });
    }).toPass(OPENED);
  await shows(35, /./);
  await page.getByRole('tab', { name: 'Orders' }).click();
  await shows(55, /^SO-10001$/);
  await expect(page.locator('.uv-sheet .uv-error-text')).toHaveCount(0);
  expect(await page.evaluate(() => (window as unknown as { sheetWorkers: Worker[] }).sheetWorkers.length)).toBe(2);
});

test('draws sparklines in their cells', async ({ page }) => {
  await page.goto('./');
  const buffer = await sparklineWorkbook();
  await page.locator('input[type=file]').setInputFiles({ name: 'trend.xlsx', mimeType: '', buffer });
  await expect(page.getByRole('grid')).toBeVisible(OPENED);
  // The columns are red, and nothing else is.
  const red = () =>
    page.locator('.uv-grid-canvas').evaluate((canvas: HTMLCanvasElement) => {
      const { data } = canvas.getContext('2d')!.getImageData(0, 0, canvas.width, canvas.height);
      let count = 0;
      for (let i = 0; i < data.length; i += 4) if (data[i] > 240 && data[i + 1] < 10 && data[i + 2] < 10) count++;
      return count;
    });
  await expect.poll(red).toBeGreaterThan(100);
  expect(await red()).toBeLessThan(2000);
});

test('asks for the password of a protected workbook', async ({ page }) => {
  await page.goto('./');
  const file = { name: 'secret.xls', mimeType: '', buffer: protectedXls('for your eyes', 'open sesame') };
  await page.locator('input[type=file]').setInputFiles(file);
  const input = page.getByLabel(/password protected/);
  await input.fill('wrong');
  await input.press('Enter');
  await expect(page.getByRole('alert')).toContainText('not correct', OPENED);
  await input.fill('open sesame');
  await input.press('Enter');
  await expect(page.locator('.uv-sheet-size')).toHaveText('1 rows × 1 columns');
  await page.getByRole('grid').click(cell(80, 35));
  await expect(page.locator('.uv-sheet-value')).toHaveText('for your eyes');
});
