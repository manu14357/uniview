import type { SupportedFormat } from '../../core/types';
import type { ModelFormat } from './shared/format';
import { step } from './step';

/** Every 3D format; see the folder of the same name. */
export const MODEL_FORMATS: readonly ModelFormat[] = [step];

/** The engine for a file. Some formats share an extension: then the bytes decide. */
export function engineFor(format: SupportedFormat, data: ArrayBuffer): string {
  const candidates = MODEL_FORMATS.filter((m) => format in m.extensions);
  const head = new Uint8Array(data, 0, Math.min(data.byteLength, 4096));
  const ascii = String.fromCharCode(...head.subarray(0, 256));
  const match = candidates.length > 1 ? candidates.find((m) => m.detect(head, ascii) === format) : undefined;
  return (match ?? candidates[0]).engine;
}
