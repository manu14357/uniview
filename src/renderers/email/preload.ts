import { formatDate } from './formatDate';
import { openEmail, prepareEmailEngine, type EmailFile } from './emailClient';

/** Reads started before the viewer was shown, by the file's bytes. */
const started = new WeakMap<ArrayBuffer, Promise<EmailFile>>();

/**
 * Start reading a mail as soon as its bytes are there: the worker reads while
 * the page shows the viewer. The viewer takes the result with
 * {@link takeEmailRead}. `data` itself is kept; the worker gets a copy.
 */
export function startEmailRead(data: ArrayBuffer): void {
  if (typeof Worker === 'undefined') return; // server rendering
  const reading = openEmail(data.slice(0));
  reading.catch(() => undefined); // reported by the viewer, if it is still shown
  started.set(data, reading);
}

/** The read that {@link startEmailRead} started for these bytes, once; or one started now. */
export function takeEmailRead(data: ArrayBuffer): Promise<EmailFile> {
  const reading = started.get(data) ?? openEmail(data.slice(0));
  started.delete(data);
  return reading;
}

/** Forget a read that no viewer will take. */
export function dropEmailRead(data: ArrayBuffer): void {
  const reading = started.get(data);
  started.delete(data);
  reading?.then(
    (file) => file.close(),
    () => undefined,
  );
}

let prepared: Promise<unknown> | null = null;

/**
 * Get ready to show an email: load the viewer and its engine, and let the
 * engine warm up. Call it when a mail is likely to be opened next, for example
 * once your page is idle. UniView does the same by itself when it is given one.
 */
export async function preloadEmail(): Promise<void> {
  if (typeof Worker === 'undefined') return; // server rendering
  prepareEmailEngine();
  prepared ??= import('./EmailRenderer').then(
    () => formatDate(0), // browsers load their date formats at the first use
    (error: unknown) => {
      prepared = null;
      throw error;
    },
  );
  await prepared;
}
