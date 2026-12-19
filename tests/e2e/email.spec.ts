import { expect, test, type Page } from '@playwright/test';

const OPENED = { timeout: 45_000 };

async function open(page: Page, name: string, content: string | Buffer) {
  await page.locator('input[type=file]').setInputFiles({ name, mimeType: '', buffer: Buffer.from(content) });
  await expect(page.locator('.info, .error-text').first()).toBeVisible(OPENED);
}

/** What the page asked of other computers, and what went wrong in it. */
function watch(page: Page) {
  const seen = { outside: [] as string[], errors: [] as string[] };
  const note = (url: string) => {
    if (/^https?:/.test(url) && !/\/\/localhost[:/]/.test(url)) seen.outside.push(url);
  };
  page.on('requestfinished', (request) => note(request.url()));
  // Browsers sometimes announce a request that the page's policy then stops.
  page.on('requestfailed', (request) => request.failure()?.errorText === 'csp' || note(request.url()));
  page.on('pageerror', (error) => seen.errors.push(error.message));
  return seen;
}

test('shows an attachment in the viewer and goes back to the message', async ({ page }) => {
  const seen = watch(page);
  await page.goto('./?file=site-report.eml');
  const subject = page.locator('.uv-email-subject');
  await expect(subject).toHaveText('Weekly site report', OPENED);
  await expect(page.locator('.uv-email-meta')).toContainText('Project Office <office@example.com>');
  await expect(page.frameLocator('.uv-email iframe').locator('img')).toHaveJSProperty('naturalWidth', 120);

  const saved = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Download orders.csv' }).click();
  expect((await saved).suggestedFilename()).toBe('orders.csv');

  await page.getByRole('button', { name: 'orders.csv 55 B' }).click();
  await expect(page.locator('.uv-email-opened .uv-toolbar')).toContainText('orders.csv', OPENED);
  await expect(subject).toHaveCount(0);
  await page.getByRole('button', { name: 'Back to the message' }).click();
  await expect(subject).toHaveText('Weekly site report');
  expect(seen).toEqual({ outside: [], errors: [] });
});

test('opens a message inside a message', async ({ page }) => {
  await page.goto('./');
  await open(
    page,
    'outer.eml',
    'Subject: Outer\nContent-Type: multipart/mixed; boundary=a\n\n--a\n\nSee below\n--a\nContent-Type: message/rfc822\n\nSubject: Inner\n\nHidden treasure\n--a--',
  );
  await page.getByRole('button', { name: /^Inner\.eml/ }).click();
  await expect(page.locator('.uv-email-opened')).toContainText('Hidden treasure', OPENED);
});

test('goes through the messages of a mailbox', async ({ page }) => {
  await page.goto('./');
  const message = (n: number) => `From a@example.com Fri Dec 11 16:30:0${n} 2026\nSubject: Number ${n}\n\nText ${n}\n\n`;
  await open(page, 'archive.mbox', message(1) + message(2) + message(3));
  const subject = page.locator('.uv-email-subject');
  await expect(subject).toHaveText('Number 1');
  await page.getByRole('button', { name: /next/i }).click();
  await expect(subject).toHaveText('Number 2');
  await expect(page.locator('.uv-email-text')).toContainText('Text 2');
});

test('keeps a hostile message from running or calling home until asked', async ({ page }) => {
  const seen = watch(page);
  await page.route('https://tracker.example/**', (route) => route.fulfill({ contentType: 'image/gif', body: 'GIF89a' }));
  await page.goto('./');
  await open(
    page,
    'hostile.eml',
    `Subject: <img src=x onerror="document.title='owned'">
Content-Type: text/html

<p><img src="https://tracker.example/before.gif"></p><!-- <head> -->
<html><head><link rel=stylesheet href="https://tracker.example/a.css"><link rel=preconnect href="https://tracker.example">
<meta http-equiv=refresh content="0;url=https://tracker.example/moved"></head>
<body onload="parent.document.title='owned'"><script>parent.document.title='owned'</script>
<style>@import "https://tracker.example/b.css"; p{background:url(https://tracker.example/c.gif)}</style>
<form action="https://tracker.example/form"><button>Send</button></form>
<iframe src="https://tracker.example/frame"></iframe><p>Read me</p></body></html>`,
  );
  const frame = page.frameLocator('.uv-email iframe');
  await expect(frame.getByText('Read me')).toBeVisible();
  await frame.getByRole('button', { name: 'Send' }).click();
  await page.waitForTimeout(300);
  expect(seen.outside).toEqual([]);
  expect(await page.title()).not.toBe('owned');
  await expect(page.locator('.uv-email-subject')).toContainText('<img src=x');

  await page.getByRole('button', { name: 'Load images' }).click();
  await expect.poll(() => seen.outside).toContain('https://tracker.example/before.gif');
});

test('makes links and quotes of a plain text readable', async ({ page }) => {
  await page.goto('./');
  await open(page, 'plain.eml', 'Subject: Plain\n\nSee https://example.com/a.\n\n> older text\n');
  const link = page.locator('.uv-email-text a');
  await expect(link).toHaveAttribute('href', 'https://example.com/a');
  await expect(link).toHaveAttribute('rel', 'noopener noreferrer');
  await expect(page.locator('.uv-email-quote')).toContainText('> older text');
});

test('says what is wrong with a file that is no email', async ({ page }) => {
  await page.goto('./');
  await open(page, 'empty.eml', '');
  await expect(page.locator('.uv-error, .uv-panel').first()).toContainText(/empty/i);
  await open(page, 'picture.msg', Buffer.from([0x89, 0x50, 0x4e, 0x47, 0, 0, 0, 0, 1, 2, 3]));
  await expect(page.locator('.error-text')).toBeVisible();
});

test('survives files picked faster than they open', async ({ page }) => {
  const seen = watch(page);
  await page.goto('./');
  const input = page.locator('input[type=file]');
  for (let i = 0; i < 12; i++) {
    await input.setInputFiles({ name: `${i}.eml`, mimeType: '', buffer: Buffer.from(`Subject: Mail ${i}\n\n${i}`) });
  }
  await expect(page.locator('.uv-email-subject')).toHaveText('Mail 11', OPENED);
  expect(seen.errors).toEqual([]);
});
