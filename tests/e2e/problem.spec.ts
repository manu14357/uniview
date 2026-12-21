import { expect, test } from '@playwright/test';

test('says what is wrong, reports it without the name of the file, and tries again', async ({ page }) => {
  let isThere = false;
  await page.route('**/none/secret-plan.txt', (route) => (isThere ? route.fulfill({ body: 'here I am' }) : route.fulfill({ status: 404, body: '' })));
  await page.goto('./');
  await page.getByPlaceholder('or paste a file URL').fill(new URL('/none/secret-plan.txt', page.url()).href);
  await page.getByRole('button', { name: 'Open', exact: true }).click();

  const problem = page.locator('.uv-problem');
  await expect(problem).toContainText('The file was not found');
  await expect(problem).toContainText('secret-plan.txt');
  const report = problem.getByRole('link', { name: 'Report this problem' });
  await expect(report).toHaveAttribute('href', /^https:\/\/github\.com\/manu14357\/uniview\/issues\/new\?title=/);
  await expect(report).toHaveAttribute('target', '_blank');
  expect(await report.getAttribute('href')).not.toContain('secret-plan');

  isThere = true;
  await problem.getByRole('button', { name: 'Try again' }).click();
  await expect(page.getByText('here I am')).toBeVisible();
  await expect(problem).toHaveCount(0);
});
