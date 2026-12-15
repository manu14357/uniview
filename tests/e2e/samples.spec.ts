import { expect, test } from '@playwright/test';

const SAMPLES = [
  'floor-plan.dwg',
  'floor-plan.dxf',
  'product-brief.pdf',
  'kickoff-notes.docx',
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
    await expect(page.locator('.info, .error-text').first()).toBeVisible({ timeout: 45_000 });
    await expect(page.locator('.error-text')).toHaveCount(0);
    await expect(page.locator('.info')).toContainText(sample.split('.').pop()!.toUpperCase());
    expect(errors).toEqual([]);
  });
}

test('reports formats it cannot show', async ({ page }) => {
  await page.goto('./');
  await page.setInputFiles('input[type=file]', {
    name: 'slides.pptx',
    mimeType: 'application/vnd.openxmlformats-officedocument.presentationml.presentation',
    buffer: Buffer.from('PK\u0003\u0004'),
  });
  await expect(page.locator('.error-text')).toContainText(/PowerPoint/);
});

// The build drops the stylesheet import in src/index.ts, as nothing marks that
// module as having side effects; the demo has to import it itself.
test('ships the viewer styles', async ({ page }) => {
  await page.goto('./?file=floor-plan.dwg');
  await expect(page.locator('.uv-toolbar')).toHaveCSS('display', 'flex');
});
