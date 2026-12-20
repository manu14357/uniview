import { WARM_UP_FILE } from './warmUpFile';

/**
 * A document with what most documents have. The engine shows it before the
 * first file comes, so that the browser has optimised it by then.
 */
export function warmUpFile(): Uint8Array<ArrayBuffer> {
  return Uint8Array.from(atob(WARM_UP_FILE), (letter) => letter.charCodeAt(0));
}
