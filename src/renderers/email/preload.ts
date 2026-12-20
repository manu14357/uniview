import { formatDate } from './formatDate';
import { openEmail, prepareEmailEngine, type EmailFile } from './emailClient';

/** A mail on its way to be open. */
export interface EmailOpening {
  file: Promise<EmailFile>;
  /** Not wanted any more: closes the mail, also when it is open already. */
  drop: () => void;
}

function beginEmail(data: ArrayBuffer): EmailOpening {
  const controller = new AbortController();
  const file = openEmail(data, controller.signal);
  const drop = () => {
    controller.abort();
    file.then(
      (opened) => opened.close(),
      () => undefined,
    );
  };
  return { file, drop };
}

/** Reads started before the viewer was shown, by the file's bytes. */
const started = new WeakMap<ArrayBuffer, EmailOpening>();

/**
 * Start reading a mail as soon as its bytes are there: the worker reads while
 * the page shows the viewer. The viewer takes the result with
 * {@link takeEmailRead}.
 */
export function startEmailRead(data: ArrayBuffer): void {
  if (typeof Worker === 'undefined') return; // server rendering
  const opening = beginEmail(data);
  opening.file.catch(() => undefined); // reported by the viewer, if it is still shown
  started.set(data, opening);
}

/** The read that {@link startEmailRead} started for these bytes, once; or one started now. */
export function takeEmailRead(data: ArrayBuffer): EmailOpening {
  const opening = started.get(data) ?? beginEmail(data);
  started.delete(data);
  return opening;
}

/** Forget a read that no viewer will take. */
export function dropEmailRead(data: ArrayBuffer): void {
  const opening = started.get(data);
  started.delete(data);
  opening?.drop();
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
