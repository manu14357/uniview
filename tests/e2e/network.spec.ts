import { expect, test } from '@playwright/test';

// One file for each way to load an engine.
const FILES = [
  ['kickoff-notes.docx', 'word_bg'],
  ['floor-plan.dxf', 'cad_engine_bg'],
  ['nist-ctc-01.stp', 'step_bg'],
];

for (const [file, engine] of FILES) {
  test(`opens ${file} although the first download of its engine breaks off`, async ({ page, context, browserName }) => {
    test.skip(browserName !== 'chromium', 'Playwright sees what workers download only here.');
    let asked = 0;
    await context.route(new RegExp(engine), async (route) => {
      if (++asked > 1) return route.continue();
      // By then the file waits for this download as well.
      await new Promise((resolve) => setTimeout(resolve, 2000));
      await route.abort('connectionreset');
    });
    await page.goto(`./?file=${file}`);
    await expect(page.locator('.info, .uv-problem').first()).toBeVisible({ timeout: 45_000 });
    await expect(page.locator('.uv-problem')).toHaveCount(0);
    expect(asked).toBeGreaterThan(1);
  });
}
