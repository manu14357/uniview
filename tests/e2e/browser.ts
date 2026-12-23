import type { Page } from '@playwright/test';

export const NO_CANVAS = 'Unlike Safari, this build of WebKit has no canvas for workers, which measure text with it.';

/** Whether workers can use the fonts of the computer. */
export const drawsInWorkers = (page: Page) => page.evaluate(() => typeof OffscreenCanvas !== 'undefined');
