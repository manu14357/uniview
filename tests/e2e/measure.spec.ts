import { expect, test, type Page } from '@playwright/test';

const measure = (page: Page) => page.getByRole('button', { name: 'Measure', exact: true });
const labels = (page: Page) => page.locator('.uv-measure-label');
const panel = (page: Page) => page.getByRole('status', { name: 'Measurement' });
async function open(page: Page, file: string) {
  await page.goto(`./?file=${file}`);
  await expect(page.locator('.uv-coords')).toHaveText(/mm$/, { timeout: 30_000 });
}

test('shows the size of a part and its holes, and takes them away again', async ({ page }) => {
  await open(page, 'nist-ctc-01.stp');
  await measure(page).click();
  await expect(labels(page)).toHaveText(['800 mm', '450 mm', '150 mm', '4 × ⌀ 35 mm', '4 × ⌀ 25 mm', '2 × ⌀ 20 mm']);
  const at = async () => (await labels(page).first().boundingBox())!;
  const before = await at();
  await page.getByRole('button', { name: 'Standard views' }).click();
  await page.getByRole('button', { name: 'Front' }).last().click();
  // They turn with the model; the side that points at the viewer has none.
  await expect(labels(page).filter({ hasText: /^450 mm$/ })).toHaveCount(0);
  expect(await at()).not.toEqual(before);
  await measure(page).click();
  await expect(labels(page)).toHaveCount(0);
});

test('measures what is clicked, and what is between two of them', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await open(page, 'nist-ctc-01.stp');
  await measure(page).click();
  await page.getByRole('button', { name: 'Standard views' }).click();
  await page.locator('.uv-model-views button', { hasText: 'Top' }).click();
  await expect(labels(page).filter({ hasText: /^150 mm$/ })).toHaveCount(0);
  // Places of the part in millimetres from its middle, as they are in the file.
  const box = (await page.locator('.uv-model-host').first().boundingBox())!;
  const scale = Math.min((box.width * 0.84) / 800, (box.height * 0.84) / 450);
  const click = (x: number, y: number) => page.mouse.click(box.x + box.width / 2 + x * scale, box.y + box.height / 2 - y * scale);
  const hole = (x: number, y: number, radius: number) => click(x + radius, y);

  await click(-400, 60);
  await expect(panel(page)).toContainText('Edge');
  await expect(panel(page)).toContainText('350 mm');
  await click(400, 60);
  await expect(panel(page)).toContainText('Distance800 mm');
  await expect(labels(page)).toHaveText(['800 mm']);

  await page.keyboard.press('Escape');
  await expect(labels(page).filter({ hasText: '⌀' })).toHaveCount(3);
  await hole(-325, 175, 17.5);
  await expect(panel(page)).toContainText('⌀ 35 mm');
  await hole(325, 175, 17.5);
  await expect(panel(page)).toContainText('Between centres650 mm');
  // A third one starts anew.
  await hole(-160, 45, 12.5);
  await expect(panel(page)).toContainText('⌀ 25 mm');
  await hole(-325, 175, 17.5);
  await expect(panel(page)).toContainText(`Between centres${Math.hypot(165, 130).toFixed(2)} mm`);
  await expect(panel(page)).toContainText('165 · 130 · 0');

  // Clears first, and then ends.
  await page.keyboard.press('Escape');
  await expect(panel(page)).toContainText('Click an edge, a hole or a face');
  await page.keyboard.press('Escape');
  await expect(panel(page)).toHaveCount(0);
  await expect(labels(page)).toHaveCount(0);
});

test('measures the selected part of an assembly in its own panel', async ({ page }) => {
  await open(page, 'gears.glb');
  await measure(page).click();
  await expect(labels(page).first()).toBeVisible();
  // While measuring, a click selects no part: the parts panel does.
  await page.getByRole('button', { name: 'Parts', exact: true }).click();
  await page.locator('.uv-part-name').last().click();
  const part = page.locator('.uv-part-view');
  await expect(part).toBeVisible();
  await expect(part.locator('.uv-measure-label').first()).toBeVisible();
  await expect(part.locator('.uv-measure-label').filter({ hasText: /mm$/ })).not.toHaveCount(0);
});
