import { defineConfig } from '@playwright/test';

// End-to-end checks against the built demo, as deployed, in one browser of
// each kind; `npm run test:e2e -- --project=chromium` runs only one. Uses
// Playwright's Chromium unless CHROME points at another Chromium build.
const port = Number(process.env.E2E_PORT) || 3100; // one per checkout when several run at a time

export default defineConfig({
  testDir: 'tests/e2e',
  timeout: 60_000,
  fullyParallel: true,
  // Software WebGL is CPU-bound: more workers only slow each other down.
  workers: 2,
  reporter: process.env.CI ? 'github' : 'list',
  use: {
    baseURL: `http://localhost:${port}/`,
    viewport: { width: 1400, height: 900 },
  },
  // WebGL2 in software when there is no GPU, as on CI runners.
  projects: [
    {
      name: 'chromium',
      use: {
        launchOptions: {
          executablePath: process.env.CHROME || undefined,
          args: ['--use-angle=swiftshader', '--enable-unsafe-swiftshader'],
        },
      },
    },
    {
      name: 'firefox',
      use: { browserName: 'firefox', launchOptions: { firefoxUserPrefs: { 'webgl.force-enabled': true } } },
    },
    { name: 'webkit', use: { browserName: 'webkit' } },
  ],
  webServer: {
    command: `npm run build:demo && npx vite preview --config vite.demo.config.ts --port ${port} --strictPort`,
    url: `http://localhost:${port}/`,
    // Another checkout may serve its own build there.
    reuseExistingServer: false,
    timeout: 180_000,
  },
});
