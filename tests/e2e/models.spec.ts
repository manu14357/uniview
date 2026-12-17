import { expect, test } from '@playwright/test';

/** The 3D samples, and what the demo says about their format. */
const MODELS = [
  ['gears.glb', 'GLB'],
  ['nist-ctc-01.stp', 'STEP'],
  ['nist-ftc-06.sldprt', 'SLDPRT'],
  ['nist-ctc-03.ipt', 'IPT'],
  ['nist-ctc-05.prt', 'Siemens NX'],
  ['nist-ctc-01.prt', 'Creo 10'],
  ['nist-ctc-03.catpart', 'CATPART'],
  ['nist-mtc-assembly.jt', 'JT'],
];

for (const [file, format] of MODELS) {
  test(`opens ${file} and its parts`, async ({ page }) => {
    const errors: string[] = [];
    page.on('console', (message) => {
      if (message.type() === 'error') errors.push(message.text());
    });
    page.on('pageerror', (error) => errors.push(error.message));

    await page.goto(`./?file=${file}`);
    await expect(page.locator('.info, .error-text').first()).toBeVisible({ timeout: 45_000 });
    await expect(page.locator('.info')).toContainText(format);

    await page.getByRole('button', { name: 'Parts', exact: true }).click();
    const part = page.locator('.uv-part').last();
    // Twice, as some mistakes only show when the first choice is cleaned up.
    for (const pressed of ['true', 'false']) {
      await part.locator('.uv-part-name').click();
      await expect(part.locator('.uv-part-name')).toHaveAttribute('aria-pressed', pressed);
    }
    await part.locator('.uv-part-eye').click();
    await expect(part).toHaveClass(/uv-layer-hidden/);
    await page.getByRole('button', { name: 'Show all' }).click();
    await expect(part).not.toHaveClass(/uv-layer-hidden/);
    await page.getByRole('button', { name: 'Edges', exact: true }).click();
    await page.getByRole('button', { name: 'Close parts' }).click();

    await expect(page.locator('.error-text')).toHaveCount(0);
    expect(errors).toEqual([]);
  });
}
