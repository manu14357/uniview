import { closeSync, openSync, readFileSync, rmSync, writeSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test } from '@playwright/test';
import { withJtSegment, withMember } from '../unit/hugeFiles';

/** Windows takes the space of a whole file, also of one with a hole. */
test.afterEach(() => rmSync(test.info().outputDir, { recursive: true, force: true }));

/** From 64 MB on, files are read in pieces of 32 MB. */
const SIZE = 80 << 20;
const OPENED = { timeout: 45_000 };

/** Writes numbered lines up to {@link SIZE}, between a start and an end; gives how many there are. */
function write(path: string, start: string, line: (n: number) => string, end = ''): number {
  const file = openSync(path, 'w');
  let size = writeSync(file, start);
  let count = 0;
  while (size < SIZE) {
    let text = '';
    for (let i = 0; i < 100_000; i++) text += line(count++);
    size += writeSync(file, text);
  }
  writeSync(file, end);
  closeSync(file);
  return count;
}

test('a large STEP file is read in pieces and shows the same model', async ({ page }, testInfo) => {
  const sample = readFileSync(join(import.meta.dirname, '../../demo/public/samples/nist-ctc-01.stp'), 'latin1');
  await page.goto('./?file=nist-ctc-01.stp');
  const size = page.locator('.uv-coords');
  await expect(size).toHaveText(/mm$/, OPENED);
  const expected = (await size.textContent())!;

  // Half of the model comes before the points that nothing uses, and half of it after them.
  const path = testInfo.outputPath('large.stp');
  const middle = sample.indexOf(';', sample.indexOf('DATA;') + sample.length / 2) + 1;
  write(path, sample.slice(0, middle) + '\n', (n) => `#${n + 5_000_000}=CARTESIAN_POINT('',(${n}.,0.,1.5));\n`, sample.slice(middle));
  await page.goto('./');
  await page.locator('input[type=file]').setInputFiles(path);
  await expect(size).toHaveText(expected, OPENED);
  await expect(page.locator('.uv-model-notes')).not.toContainText('Loading', OPENED);
  await expect(page.locator('.uv-load-time')).toHaveText(/^[\d,]+ ms$/);
});

test('a large text file is read in pieces, up to its last line', async ({ page }, testInfo) => {
  const path = testInfo.outputPath('large.log');
  const count = write(path, 'Größe\n', (n) => `Zeile ${n} für Müller\n`, 'the end');
  await page.goto('./');
  await page.locator('input[type=file]').setInputFiles(path);
  await expect(page.getByText('Zeile 3 für Müller', { exact: true })).toBeVisible(OPENED);
  await expect(page.locator('.info')).toContainText('UTF-8');
  await page.locator('.uv-text-scroll').evaluate((el) => (el.scrollTop = el.scrollHeight));
  await expect(page.getByText('the end', { exact: true })).toBeInViewport();
  await page.getByRole('searchbox', { name: 'Find in text' }).fill(`zeile ${count - 1} `);
  await expect(page.locator('.uv-mark-active')).toBeInViewport(OPENED);
});

test('a CSV file can have more rows than a spreadsheet', async ({ page }, testInfo) => {
  const path = testInfo.outputPath('large.csv');
  const count = write(path, 'number,town\n', (n) => `${n},Town ${n % 100}\n`);
  expect(count).toBeGreaterThan(1_048_576);
  await page.goto('./');
  await page.locator('input[type=file]').setInputFiles(path);
  await expect(page.locator('.uv-sheet-size')).toHaveText(`${(count + 1).toLocaleString('en')} rows × 2 columns`, OPENED);
  const grid = page.getByRole('grid');
  await grid.click({ position: { x: 80, y: 60 } });
  await grid.press('Control+End');
  await expect(page.locator('.uv-sheet-value')).toHaveText(`Town ${(count - 1) % 100}`);
});

/** Writes the start and the end of a file: the disk need not hold what is between them, and nobody reads it. */
async function writeHuge(path: string, huge: Blob, needed: number) {
  const file = openSync(path, 'w');
  for (const from of [0, huge.size - needed]) {
    writeSync(file, new Uint8Array(await huge.slice(from, from + needed).arrayBuffer()), 0, needed, from);
  }
  closeSync(file);
}

test('of a JT file above 2.1 GB only the parts that are shown are read', async ({ page }, testInfo) => {
  const small = join(import.meta.dirname, '../../src/renderers/model/jt/rust/assets/warm-up.jt');
  await page.goto('./');
  const input = page.locator('input[type=file]');
  const size = page.locator('.uv-coords');
  await input.setInputFiles(small);
  await expect(size).toHaveText(/mm$/, OPENED);
  const expected = (await size.textContent())!;

  const exactShape = 17;
  const file = readFileSync(small);
  const path = testInfo.outputPath('huge.jt');
  await writeHuge(path, withJtSegment(file, exactShape, 2.5e9), file.length + 1000);
  await page.goto('./');
  await input.setInputFiles(path);
  await expect(size).toHaveText(expected, OPENED);
  await expect(page.locator('.uv-load-time')).toHaveText(/^[\d,]+ ms$/);
});

test('a presentation opens without the films in it', async ({ page }, testInfo) => {
  const file = readFileSync(join(import.meta.dirname, '../../demo/public/samples/project-review.pptx'));
  const path = testInfo.outputPath('huge.pptx');
  await writeHuge(path, withMember(file, 'ppt/media/media1.mp4', 2.5e9), file.length + 1000);
  await page.goto('./');
  await page.locator('input[type=file]').setInputFiles(path);
  await expect(page.locator('.uv-page-text').first()).toContainText('Controls upgrade', OPENED);
  await expect(page.locator('.info')).toContainText('PPTX');
});

/** A gray page of 1600 × 1000 pixels, dark on the left, whose pixels are at the end of a huge BigTIFF file. */
function hugeTiff(size: number) {
  const [width, height] = [1600, 1000];
  const pixels = Buffer.alloc(width * height, 40);
  for (let y = 0; y < height; y++) pixels.fill(200, y * width + width / 2, (y + 1) * width);
  const tags = [[256, width], [257, height], [258, 8], [259, 1], [262, 1], [273, size - pixels.length], [278, height], [279, pixels.length]];
  const head = Buffer.alloc(16 + 8 + tags.length * 20 + 8);
  head.write('II');
  head.writeUInt16LE(43, 2);
  head.writeUInt16LE(8, 4);
  head.writeUInt32LE(16, 8);
  head.writeUInt32LE(tags.length, 16);
  tags.forEach(([tag, value], i) => {
    const at = 24 + i * 20;
    head.writeUInt16LE(tag, at);
    head.writeUInt16LE(16, at + 2);
    head.writeUInt32LE(1, at + 4);
    head.writeBigUInt64LE(BigInt(value), at + 12);
  });
  return { head, pixels };
}

test('of a TIFF file above 2.1 GB only the page that is shown is read', async ({ page }, testInfo) => {
  const size = 2.5e9;
  const { head, pixels } = hugeTiff(size);
  const path = testInfo.outputPath('huge.tif');
  const file = openSync(path, 'w');
  writeSync(file, head, 0, head.length, 0);
  writeSync(file, pixels, 0, pixels.length, size - pixels.length);
  closeSync(file);
  await page.goto('./');
  await page.locator('input[type=file]').setInputFiles(path);
  await expect(page.locator('.uv-image-info')).toContainText('1600 × 1000 px', OPENED);
  const canvas = page.locator('.uv-image canvas').first();
  await expect(canvas).toBeVisible();
  const grays = await canvas.evaluate((el: HTMLCanvasElement) =>
    [0.25, 0.75].map((x) => el.getContext('2d')!.getImageData(el.width * x, el.height / 2, 1, 1).data[0]),
  );
  expect(grays).toEqual([40, 200]);
  await expect(page.locator('.uv-image-problem')).toHaveCount(0);
});
