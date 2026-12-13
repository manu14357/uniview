import { defineConfig } from '@playwright/test';

// End-to-end checks against the built demo, as deployed. Uses Playwright's Chromium unless
// CHROME points at another Chromium build.
export default defineConfig({
  testDir: 'tests/e2e',
  timeout: 60_000,
  fullyParallel: true,
  // Software WebGL is CPU-bound: more workers only slow each other down.
  workers: 2,
  reporter: process.env.CI ? 'github' : 'list',
  use: {
    baseURL: 'http://localhost:3100/',
    viewport: { width: 1400, height: 900 },
    launchOptions: {
      executablePath: process.env.CHROME || undefined,
      // Software WebGL2 when there is no GPU, as on CI runners.
      args: ['--use-angle=swiftshader', '--enable-unsafe-swiftshader'],
    },
  },
  webServer: {
    command: 'npm run build:demo && npx vite preview --config vite.demo.config.ts --port 3100 --strictPort',
    url: 'http://localhost:3100/',
    reuseExistingServer: !process.env.CI,
    timeout: 180_000,
  },
});
