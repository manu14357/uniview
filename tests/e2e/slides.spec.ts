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
    await expect(page.locator('.uv-problem')).toHaveCount(0);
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
    await expect(page.locator('.uv-problem')).toHaveCount(0);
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
  await expect(page.locator('.uv-problem')).toBeVisible(OPENED);
  await input.setInputFiles({ name: 'half.pptx', mimeType: '', buffer: readFileSync(DECK).subarray(0, 9000) });
  await expect(page.locator('.uv-problem')).toBeVisible(OPENED);
  await input.setInputFiles(DECK);
  await expect(page.locator('.info')).toContainText('PPTX', OPENED);
  await expect(page.locator('.uv-problem')).toHaveCount(0);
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

/** A deck whose slides are one picture each, all of different colours. */
async function colorful(slides: number): Promise<Buffer> {
  const office = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
  const spaces = `xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="${office}"`;
  const relations = (all: [string, string][]) =>
    `<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">${all
      .map(([type, target], i) => `<Relationship Id="rId${i + 1}" Type="${office}/${type}" Target="${target}"/>`)
      .join('')}</Relationships>`;
  const zip = new JSZip();
  const numbers = Array.from({ length: slides }, (_, i) => i + 1);
  zip.file('_rels/.rels', relations([['officeDocument', 'ppt/presentation.xml']]));
  zip.file('ppt/_rels/presentation.xml.rels', relations(numbers.map((n) => ['slide', `slides/slide${n}.xml`])));
  const ids = numbers.map((n) => `<p:sldId id="${255 + n}" r:id="rId${n}"/>`).join('');
  zip.file('ppt/presentation.xml', `<p:presentation ${spaces}><p:sldIdLst>${ids}</p:sldIdLst><p:sldSz cx="9144000" cy="5143500"/></p:presentation>`);
  for (const n of numbers) {
    const place = '<a:xfrm><a:off x="0" y="0"/><a:ext cx="9144000" cy="5143500"/></a:xfrm>';
    const picture = `<p:pic><p:nvPicPr/><p:blipFill><a:blip r:embed="rId1"/><a:stretch/></p:blipFill><p:spPr>${place}</p:spPr></p:pic>`;
    zip.file(`ppt/slides/slide${n}.xml`, `<p:sld ${spaces}><p:cSld><p:spTree>${picture}</p:spTree></p:cSld></p:sld>`);
    zip.file(`ppt/slides/_rels/slide${n}.xml.rels`, relations([['image', `../media/${n}.svg`]]));
    const fill = `rgb(${n * 10},${250 - n * 10},100)`;
    zip.file(`ppt/media/${n}.svg`, `<svg xmlns="http://www.w3.org/2000/svg" width="90" height="50"><rect width="90" height="50" fill="${fill}"/></svg>`);
  }
  return zip.generateAsync({ type: 'nodebuffer' });
}

test('shows the right pictures after the engine was replaced while nobody turned a slide', async ({ page }) => {
  // Keeps the workers, to stop one as a crash would.
  await page.addInitScript(() => {
    const workers: Worker[] = [];
    const Original = window.Worker;
    window.Worker = class extends Original {
      constructor(url: string | URL, options?: WorkerOptions) {
        super(url, options);
        if (String(url).includes('slides')) workers.push(this);
      }
    };
    Object.assign(window, { slidesWorkers: workers });
  });
  await page.goto('./');
  await page.locator('input[type=file]').setInputFiles({ name: 'colors.pptx', mimeType: '', buffer: await colorful(20) });
  /** The colour in the middle of a slide. */
  const middle = (slide: number) =>
    page
      .getByRole('group', { name: `Slide ${slide}`, exact: true })
      .locator('canvas')
      .evaluate((canvas: HTMLCanvasElement) =>
        [...canvas.getContext('2d')!.getImageData(canvas.width >> 1, canvas.height >> 1, 1, 1).data].slice(0, 3),
      )
      .catch(() => null);
  const shows = (slide: number) => expect.poll(() => middle(slide), OPENED).toEqual([slide * 10, 250 - slide * 10, 100]);
  await shows(1);
  const view = page.locator('.uv-pages');
  await view.press('PageDown');
  await shows(2);
  const workers = await page.evaluate(() => {
    const { slidesWorkers } = window as unknown as { slidesWorkers: Worker[] };
    slidesWorkers[slidesWorkers.length - 1].dispatchEvent(new ErrorEvent('error', { message: 'stopped' }));
    return slidesWorkers.length;
  });
  await view.press('End');
  await shows(20);
  await view.press('Home');
  await shows(1);
  expect(await page.evaluate(() => (window as unknown as { slidesWorkers: Worker[] }).slidesWorkers.length)).toBe(workers + 1);
});
