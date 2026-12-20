import { EngineFile } from '../shared/engineFile';
import { EngineHost, isGone } from '../shared/engineHost';
import { emailEngineUrl } from './engineUrl';
import type { EmailApi, EmailMessage } from './protocol';

const host = new EngineHost<EmailApi>(
  () => new Worker(new URL('./email.worker.ts', import.meta.url), { type: 'module', name: 'uniview-email' }),
  emailEngineUrl,
);

/** Start the worker and load the engine, so that a mail only has to be read. */
export const prepareEmailEngine = () => host.prepare();

/** A document in RTF as HTML; the engine reads it because Outlook writes mail in it. `data` is kept. */
export async function readRichText(data: ArrayBuffer, signal: AbortSignal): Promise<string> {
  const read = () => {
    const copy = data.slice(0);
    return host.call('richText', [copy], { transfer: [copy], signal });
  };
  // Another file may have stopped the engine meanwhile; this one gets a second chance.
  return read().catch((error: unknown) => {
    if (!isGone(error)) throw error;
    return read();
  });
}

/** An opened mail file. Close it when it is no longer shown. */
export interface EmailFile {
  /** Messages in the file: one, except in a mailbox. */
  count: number;
  first: EmailMessage;
  message: (number: number) => Promise<EmailMessage>;
  attachment: (number: number, index: number) => Promise<Uint8Array<ArrayBuffer>>;
  close: () => void;
}

/**
 * Open a mail file of any kind. `data` is kept: the worker gets a copy. Abort
 * `signal` when the file is no longer wanted before it is open.
 */
export async function openEmail(data: ArrayBuffer, signal?: AbortSignal): Promise<EmailFile> {
  const file = new EngineFile({
    open: (id, signal) => {
      const copy = data.slice(0);
      return host.call('open', [id, copy], { transfer: [copy], signal });
    },
    close: (id) => host.call('close', [id]),
  });
  const { count, message } = await file.open(signal);
  return {
    count,
    first: message,
    message: (number) => file.call((id) => host.call('message', [id, number])),
    attachment: (number, index) => file.call((id) => host.call('attachment', [id, number, index])),
    close: () => file.close(),
  };
}
