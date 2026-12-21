import { readFileSync } from 'node:fs';
import { expect, test } from '@playwright/test';

// A viewer is often a small part of a wide window, such as one of two side by side.
test('the toolbar follows the width of the viewer, not of the window', async ({ page }) => {
  await page.goto('./');
  await page.setInputFiles('input[type=file]', {
    name: 'A long name of a file that somebody saved after the third review of the site.pdf',
    mimeType: '',
    buffer: readFileSync('demo/public/samples/product-brief.pdf'),
  });
  await expect(page.locator('.info')).toBeVisible({ timeout: 45_000 });
  const toolbar = page.locator('.uv-toolbar');
  const wide = (await toolbar.boundingBox())!.height;
  for (const width of [500, 320]) {
    await page.locator('.uv-root').evaluate((root, value) => (root.style.width = `${value}px`), width);
    await expect.poll(async () => (await toolbar.boundingBox())!.height).toBeGreaterThan(wide);
    const faults = await toolbar.evaluate((bar) => {
      const outer = bar.getBoundingClientRect();
      const parts = [...bar.querySelectorAll('button, .uv-page-number, .uv-file-name, .uv-badge, .uv-load-time')].map((part) =>
        part.getBoundingClientRect(),
      );
      const overlap = parts.some((a, i) =>
        parts.slice(i + 1).some((b) => a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom),
      );
      return { overlap, outside: parts.some((part) => part.left < outer.left || part.right > outer.right) };
    });
    expect(faults).toEqual({ overlap: false, outside: false });
    expect((await page.locator('.uv-file-name').boundingBox())!.width).toBeGreaterThan(150);
  }
  await page.locator('.uv-root').evaluate((root) => (root.style.width = ''));
  await expect.poll(async () => (await toolbar.boundingBox())!.height).toBe(wide);
});
