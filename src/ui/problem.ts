import { TooLargeError } from '../core/largeFile';
import { FetchError } from '../core/loadSource';
import type { ViewerError } from '../core/types';

declare const __UNIVIEW_VERSION__: string | undefined;
/** Tests run without it. */
const VERSION = typeof __UNIVIEW_VERSION__ === 'string' ? __UNIVIEW_VERSION__ : 'not known';

/** An error in words for the person who wanted to see the file. */
export interface Problem {
  /** `fault` when something went wrong, `limit` when the file is fine but not for this viewer. */
  tone: 'fault' | 'limit';
  title: string;
  text: string;
  /** What the person can do about it. */
  advice?: string;
  /** What only helps those who look for the cause. */
  detail?: string;
  canRetry: boolean;
}

const OUT_OF_MEMORY = /allocation failed|out of memory|not enough memory|could not allocate|invalid (array|string|typed array|array buffer) length|exceeds the supported|memory\.grow/i;
/** Words of browsers and engines, not meant for readers. "This is not an IGES file" is. */
const TECHNICAL = /\b(undefined|null|unreachable|wasm|memory access|table index|call stack|recursive|recursion|out of bounds|postMessage|DataCloneError)\b|is not (a (function|constructor|valid|non-null)|an (object|instance)|iterable|defined)\b|^\w*Error\b|^Failed to|^Unexpected /i;
const CANNOT_READ = /^NotReadableError$|^NotFoundError$/;

const nameOf = (cause: unknown) => (cause instanceof Error || cause instanceof DOMException ? cause.name : '');

function ofDownload(message: string, status?: number): Problem {
  const base = { tone: 'fault' as const, canRetry: true };
  const detail = status ? `HTTP ${status}` : undefined;
  if (status === 404 || status === 410) {
    return { ...base, detail, title: 'The file was not found', text: 'There is no file at this address.', advice: 'Check the address, or ask for a new link.' };
  }
  if (status === 401 || status === 403) {
    return { ...base, detail, title: 'You have no access to this file', text: 'Its server did not allow the download.', advice: 'Sign in again, or ask the owner of the file for access.' };
  }
  if (status && status >= 500) {
    return { ...base, detail, title: 'The server has a problem', text: 'It could not send the file just now.', advice: 'Wait a moment, then try again.' };
  }
  return { ...base, detail, title: 'The file could not be downloaded', text: message, advice: 'Check the connection, then try again.' };
}

export function explain({ code, message, cause }: ViewerError): Problem {
  if (cause instanceof TooLargeError) {
    return {
      tone: 'limit',
      title: 'This file is too large to preview',
      text: message,
      advice: 'Download it and open it in the program it was made with.',
      canRetry: false,
    };
  }
  if (code === 'FETCH_FAILED') return ofDownload(message, cause instanceof FetchError ? cause.status : undefined);
  if (code === 'UNKNOWN_FORMAT') return { tone: 'limit', title: 'This kind of file is not known', text: message, canRetry: false };
  if (code === 'UNSUPPORTED_FORMAT') return { tone: 'limit', title: 'No preview for this kind of file', text: message, canRetry: false };
  if (code === 'WEBGL_UNAVAILABLE') {
    return {
      tone: 'fault',
      title: '3D graphics are switched off',
      text: message,
      advice: 'Turn on graphics acceleration in the settings of the browser, then restart it.',
      canRetry: true,
    };
  }
  if (CANNOT_READ.test(nameOf(cause))) {
    return {
      tone: 'fault',
      title: 'The file could not be read',
      text: 'It may have been moved, changed or deleted since you chose it.',
      advice: 'Choose the file again.',
      detail: message,
      canRetry: true,
    };
  }
  if (OUT_OF_MEMORY.test(message)) {
    return {
      tone: 'fault',
      title: 'Not enough memory for this file',
      text: 'The browser could not get the memory that this file needs.',
      advice: 'Close other tabs and programs, then try again.',
      detail: message,
      canRetry: true,
    };
  }
  if (/^This file is empty\.?$/.test(message)) {
    return { tone: 'limit', title: 'This file is empty', text: 'There is nothing in it to show.', advice: 'It may not have been copied completely. Ask for a new copy.', canRetry: false };
  }
  if (TECHNICAL.test(message) || /^(Type|Range|Reference|Syntax|Runtime)Error$/.test(nameOf(cause))) {
    return {
      tone: 'fault',
      title: 'Something went wrong with this file',
      text: 'The viewer could not show it. The file itself is not changed.',
      advice: 'Try again. If it happens again, please report it, so that it can be fixed.',
      detail: message,
      canRetry: true,
    };
  }
  return { tone: 'fault', title: 'This file could not be opened', text: message, canRetry: true };
}

const ISSUES = 'https://github.com/manu14357/uniview/issues/new';

/** What is known of the file when it could not be shown. */
export interface ProblemFile {
  name: string;
  size?: number;
}

/**
 * A new issue about the problem, filled in as far as it is known. Anyone can
 * read issues, so the name of the file is left out, also from the message.
 */
export function reportUrl(error: ViewerError, file?: ProblemFile): string {
  const without = (text: string) => (file?.name ? text.replaceAll(file.name, '(file name)') : text).replace(/\b(https?|blob|file):\S+/g, '(address)');
  const ending = /\.(\w{1,10})$/.exec(file?.name ?? '')?.[1].toLowerCase();
  const kind = error.format ?? ending;
  const { title } = explain(error);
  const body = [
    '**What happened**',
    '',
    '<!-- What did you do, and what did you expect? This page is public: do not add confidential files or names. -->',
    '',
    '**Details**',
    '',
    `- Problem: ${title} (\`${error.code}\`)`,
    `- Message: ${without(error.message).slice(0, 600)}`,
    `- Format: ${kind ?? 'not known'}`,
    ...(file?.size ? [`- Size: ${formatSize(file.size)}`] : []),
    `- UniView: ${VERSION}`,
    `- Browser: ${navigator.userAgent}`,
  ].join('\n');
  return `${ISSUES}?${new URLSearchParams({ title: `${kind ? `${kind.toUpperCase()}: ` : ''}${title}`, body })}`;
}

/** Such as `2.2 GB`. */
export function formatSize(bytes: number): string {
  const units = ['bytes', 'KB', 'MB', 'GB'];
  const unit = Math.min(units.length - 1, Math.floor(Math.log10(Math.max(1, bytes)) / 3));
  const value = bytes / 1000 ** unit;
  return `${value.toLocaleString('en', { maximumFractionDigits: value < 10 && unit ? 1 : 0 })} ${units[unit]}`;
}
