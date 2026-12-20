import { EngineHost } from '../shared/engineHost';
import { emailEngineUrl } from './engineUrl';
import type { EmailApi, EmailMessage } from './protocol';

const host = new EngineHost<EmailApi>(
  () => new Worker(new URL('./email.worker.ts', import.meta.url), { type: 'module', name: 'uniview-email' }),
  emailEngineUrl,
);

/** Start the worker and load the engine, so that a mail only has to be read. */
export const prepareEmailEngine = () => host.prepare();

/** A document in RTF as HTML; the engine reads it because Outlook writes mail in it. `data` is gone afterwards. */
export const readRichText = (data: ArrayBuffer) => host.call('richText', [data], { transfer: [data] });

let nextFile = 1;

/** An opened mail file. Close it when it is no longer shown. */
export interface EmailFile {
  /** Messages in the file: one, except in a mailbox. */
  count: number;
  first: EmailMessage;
  message: (number: number) => Promise<EmailMessage>;
  attachment: (number: number, index: number) => Promise<Uint8Array<ArrayBuffer>>;
  close: () => void;
}

/** Open a mail file of any kind. `data` is handed to the worker and gone afterwards. */
export async function openEmail(data: ArrayBuffer): Promise<EmailFile> {
  const file = nextFile++;
  const { count, message } = await host.call('open', [file, data], { transfer: [data] });
  return {
    count,
    first: message,
    message: (number) => host.call('message', [file, number]),
    attachment: (number, index) => host.call('attachment', [file, number, index]),
    close: () => void host.call('close', [file]).catch(() => undefined),
  };
}
