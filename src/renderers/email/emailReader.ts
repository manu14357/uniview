import { attachment, close, count, message, open, rich_text } from './engine/email.js';
import type { EmailApi, EmailMessage } from './protocol';

/** The page's number of a file, and the engine's. */
const files = new Map<number, number>();

function engineFile(file: number): number {
  const found = files.get(file);
  if (found === undefined) throw new Error('[closed] This email was closed.');
  return found;
}

function readMessage(file: number, number: number): EmailMessage {
  const [description, html, text] = message(file, number) as [string, string | undefined, string | undefined];
  return { ...(JSON.parse(description) as EmailMessage), html, text };
}

/** The engine's functions as the page calls them, through the worker. */
export const emailReader: EmailApi = {
  open(file, data) {
    const opened = open(new Uint8Array(data));
    emailReader.close(file); // opened again
    files.set(file, opened);
    return { count: count(opened), message: readMessage(opened, 0) };
  },
  message: (file, number) => readMessage(engineFile(file), number),
  attachment: (file, number, index) => attachment(engineFile(file), number, index) as Uint8Array<ArrayBuffer>,
  close(file) {
    const opened = files.get(file);
    if (opened !== undefined) close(opened);
    files.delete(file);
  },
  richText: (data) => rich_text(new Uint8Array(data)),
};
