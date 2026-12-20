import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterAll, beforeAll, expect, it, vi } from 'vitest';
import { openEmail, readRichText, type EmailFile } from '../../src/renderers/email/emailClient';
import { emailReader } from '../../src/renderers/email/emailReader';
import { initSync } from '../../src/renderers/email/engine/email.js';
import type { EngineRequest } from '../../src/renderers/shared/engineProtocol';
import { serveEngine, type EngineScope } from '../../src/renderers/shared/engineServe';

/** What this call is about to do to the engine. */
let trapNext = false;
let workers = 0;

/** The real engine, in a worker that forgets its files when it is replaced, as a real one does. */
class FakeWorker {
  onmessage: ((event: { data: unknown }) => void) | null = null;
  private readonly files = new Set<number>();
  private terminated = false;
  private readonly scope: EngineScope = {
    onmessage: null,
    postMessage: (data) => setTimeout(() => !this.terminated && this.onmessage?.({ data })),
  };
  constructor() {
    workers++;
    const known = (file: number) => {
      if (trapNext) {
        trapNext = false;
        throw new WebAssembly.RuntimeError('unreachable');
      }
      if (!this.files.has(file)) throw new Error('[closed] This email was closed.');
    };
    serveEngine(
      {
        load: () => Promise.resolve(),
        methods: {
          open: (file: number, data: ArrayBuffer) => (this.files.add(file), known(file), emailReader.open(file, data)),
          message: (file: number, number: number) => (known(file), emailReader.message(file, number)),
          attachment: (file: number, number: number, index: number) => (known(file), emailReader.attachment(file, number, index)),
          richText: (data: ArrayBuffer) => (this.files.add(0), known(0), emailReader.richText(data)),
          close: (file: number) => (this.files.delete(file), emailReader.close(file)),
        },
      },
      this.scope,
    );
  }
  postMessage(data: EngineRequest) {
    setTimeout(() => !this.terminated && this.scope.onmessage?.({ data } as MessageEvent));
  }
  terminate() {
    this.terminated = true;
  }
}

const bytes = (text: string) => new TextEncoder().encode(text).buffer as ArrayBuffer;
const mailbox = (who: string) =>
  bytes(
    `From a Fri Dec 11 16:30:00 2026\nSubject: ${who} 1\n\n1\n\nFrom a Fri Dec 11 16:30:00 2026\nSubject: ${who} 2\n` +
      `Content-Type: text/x; name=${who}.txt\nContent-Disposition: attachment\n\n${who}\n`,
  );

beforeAll(() => {
  vi.stubGlobal('Worker', FakeWorker);
  const engine = join(import.meta.dirname, '../../src/renderers/email/engine/email_bg.wasm');
  initSync({ module: readFileSync(engine) });
});
afterAll(() => vi.unstubAllGlobals());

it('goes on with its own messages after another file stopped the engine', async () => {
  const ann = await openEmail(mailbox('ann'));
  const ben = await openEmail(mailbox('ben'));
  trapNext = true;
  await expect(openEmail(mailbox('eve'))).resolves.toMatchObject({ count: 2 }); // the second time it opens
  expect(workers).toBe(2);

  expect((await ben.message(1)).subject).toBe('ben 2');
  expect((await ann.message(1)).subject).toBe('ann 2');
  expect(new TextDecoder().decode(await ann.attachment(1, 0))).toContain('ann');
  ann.close();
  await expect(ann.message(0)).rejects.toMatchObject({ code: 'closed' });
  expect((await ben.message(0)).subject).toBe('ben 1');
  ben.close();
});

it('gives up a file that is not wanted any more, and keeps the bytes of every file', async () => {
  const data = mailbox('ann');
  const leaving = new AbortController();
  const opening: Promise<EmailFile> = openEmail(data, leaving.signal);
  leaving.abort();
  await expect(opening).rejects.toMatchObject({ name: 'AbortError' });
  expect(data.byteLength).toBeGreaterThan(0);
  const again = await openEmail(data);
  expect(again.first.subject).toBe('ann 1');
  again.close();
});

it('reads rich text once more when the engine was stopped', async () => {
  const data = bytes('{\\rtf1 Hello}');
  trapNext = true;
  expect(await readRichText(data, new AbortController().signal)).toContain('Hello');
  expect(data.byteLength).toBe(13);
});
