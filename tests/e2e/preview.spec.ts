import { expect, test } from '@playwright/test';

const ENGINE = /\.wasm/;

for (const file of ['nist-ftc-06.sldprt', 'nist-ctc-03.ipt', 'nist-ctc-05.prt', 'nist-ctc-01.prt', 'nist-ctc-03.catpart']) {
  test(`shows the picture saved in ${file}`, async ({ page }) => {
    await page.goto(`./?file=${file}&preview_img=true`);
    const picture = page.locator('.uv-saved canvas');
    await expect(picture).toBeVisible();
    // It fills the view, or is four times as large as it was saved.
    const { isLarge, isInside } = await picture.evaluate((canvas: HTMLCanvasElement) => {
      const [box, view] = [canvas.getBoundingClientRect(), canvas.parentElement!.getBoundingClientRect()];
      const [x, y] = [box.width / view.width, box.height / view.height];
      return { isLarge: (x > 0.9 || box.width >= canvas.width * 4 - 1) && (y > 0.9 || box.height >= canvas.height * 4 - 1), isInside: x <= 1 && y <= 1 };
    });
    expect([isLarge, isInside]).toEqual([true, true]);
    await expect(page.locator('.uv-toolbar').getByRole('button', { name: 'Open 3D model' })).toBeVisible();
    await expect(page.locator('.uv-load-time')).toHaveText(/ ms$/);
  });
}

test('opens the model from the picture', async ({ page }) => {
  await page.goto('./?file=nist-ftc-06.sldprt&preview_img=true');
  await page.getByRole('button', { name: 'Open 3D model' }).click();
  await expect(page.locator('.uv-saved')).toHaveCount(0, { timeout: 45_000 });
  await expect(page.locator('.uv-root canvas').first()).toBeVisible();
  await expect(page.locator('.uv-problem')).toHaveCount(0);
});

for (const file of ['nist-ctc-01.stp', 'nist-mtc-assembly.jt']) {
  test(`draws a picture for ${file}, which holds none`, async ({ page }) => {
    await page.goto(`./?file=${file}&preview_img=true`);
    const picture = page.locator('.uv-saved canvas');
    await expect(picture).toBeVisible({ timeout: 45_000 });
    // The model, and not only its background.
    const colors = await picture.evaluate((canvas: HTMLCanvasElement) => {
      const { data } = canvas.getContext('2d')!.getImageData(0, 0, canvas.width, canvas.height);
      return new Set(new Uint32Array(data.buffer)).size;
    });
    expect(colors).toBeGreaterThan(20);
    await expect(page.locator('.uv-model-canvas')).toHaveCount(0);
    await expect(page.locator('.uv-load-time')).toHaveText(/ (ms|s)$/);
    await page.getByRole('button', { name: 'Open 3D model' }).click();
    await expect(page.locator('.uv-coords')).toHaveText(/mm$/, { timeout: 45_000 });
  });
}

test('shows drawings and documents as always', async ({ page }) => {
  await page.goto('./?file=plate.slddrw&preview_img=true');
  await expect(page.locator('.uv-root canvas').first()).toBeVisible({ timeout: 45_000 });
  await expect(page.locator('.uv-saved')).toHaveCount(0);
});

test('takes a white picture for none', async ({ page }) => {
  // A FreeCAD file, as small as it gets, made here with a picture of one colour or of two.
  const drop = (colors: string[]) =>
    page.evaluate(async (colors) => {
      const canvas = Object.assign(document.createElement('canvas'), { width: 64, height: 64 });
      const context = canvas.getContext('2d')!;
      colors.forEach((color, i) => {
        context.fillStyle = color;
        context.fillRect(i * 20, i * 20, 64, 64);
      });
      const picture = new Uint8Array(await (await new Promise<Blob>((done) => canvas.toBlob((b) => done(b!)))).arrayBuffer());
      const name = new TextEncoder().encode('thumbnails/Thumbnail.png');
      const file = new Uint8Array(30 + name.length + picture.length + 46 + name.length + 22);
      const view = new DataView(file.buffer);
      const entry = (at: number, signature: number, fields: number) => {
        view.setUint32(at, signature, true);
        view.setUint32(fields + 14, picture.length, true);
        view.setUint32(fields + 18, picture.length, true);
        view.setUint16(fields + 22, name.length, true);
      };
      entry(0, 0x04034b50, 4);
      file.set(name, 30);
      file.set(picture, 30 + name.length);
      const list = 30 + name.length + picture.length;
      entry(list, 0x02014b50, list + 6);
      file.set(name, list + 46);
      const end = list + 46 + name.length;
      view.setUint32(end, 0x06054b50, true);
      view.setUint16(end + 8, 1, true);
      view.setUint16(end + 10, 1, true);
      view.setUint32(end + 12, 46 + name.length, true);
      view.setUint32(end + 16, list, true);
      const transfer = new DataTransfer();
      transfer.items.add(new File([file], 'box.FCStd'));
      const input = document.querySelector<HTMLInputElement>('input[type=file]')!;
      input.files = transfer.files;
      input.dispatchEvent(new Event('change', { bubbles: true }));
    }, colors);
  await page.goto('./?preview_img=true');
  await drop(['#fff', '#c33']);
  await expect(page.locator('.uv-saved canvas')).toBeVisible();
  await drop(['#fff']);
  await expect(page.getByText('No preview picture in this file')).toBeVisible();
});

test('reads only a part of the file, and no engine', async ({ page, browserName }) => {
  test.skip(browserName !== 'chromium', 'Counted once.');
  // The demo gets engines ready when it is idle; not in this test.
  await page.addInitScript(() => {
    window.requestIdleCallback = () => 0;
  });
  const asked: string[] = [];
  let sent = 0;
  page.on('response', async (response) => {
    asked.push(response.url());
    if (response.url().endsWith('.sldprt')) sent += Number(response.headers()['content-length'] ?? 0);
  });
  await page.goto('./?file=nist-ftc-06.sldprt&preview_img=true');
  await expect(page.locator('.uv-saved canvas')).toBeVisible();
  expect(asked.filter((url) => ENGINE.test(url))).toEqual([]);
  const read = sent;
  expect(read).toBeGreaterThan(0);
  const size = await page.evaluate(async () => (await (await fetch('samples/nist-ftc-06.sldprt')).blob()).size);
  expect(read).toBeLessThan(size / 2);
});
