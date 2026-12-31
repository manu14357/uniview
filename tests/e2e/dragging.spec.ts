import { expect, test } from '@playwright/test';

test('a file is dragged by its name to another place of the page', async ({ page }) => {
  await page.goto('./?file=orders.csv');
  const name = page.locator('.uv-toolbar-file');
  await expect(name).toContainText('orders.csv');
  await page.evaluate(() => {
    const { getDraggedFile, hasDraggedFile } = window as unknown as typeof import('../../src');
    const place = Object.assign(document.createElement('div'), { id: 'order', textContent: 'Drop here' });
    place.style.cssText = 'position:fixed;left:20px;bottom:20px;width:200px;height:80px;z-index:99;background:#ddd';
    place.addEventListener('dragover', (event) => hasDraggedFile(event.dataTransfer!) && event.preventDefault());
    place.addEventListener('drop', (event) => {
      event.preventDefault();
      place.textContent = JSON.stringify(getDraggedFile(event.dataTransfer!));
    });
    document.body.append(place);
  });
  await name.dragTo(page.locator('#order'));
  await expect(page.locator('#order')).toContainText('"name":"orders.csv"');
  await expect(page.locator('#order')).toContainText(/"url":"http:[^"]*samples\/orders\.csv"/);
});
