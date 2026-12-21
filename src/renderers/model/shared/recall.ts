import type { IsKnown } from '../../../core/loadSource';
import { LEAST_REMEMBERED, modelKey, recallModel, rememberModel, type Remembered } from './remembered';

/** Looks for one file among the remembered models while it is loaded. */
export interface Recall {
  /** For `loadSource`: whether the model is there, so that the file is not needed. */
  isKnown: IsKnown;
  /** The model, once `isKnown` has found it. */
  found: Remembered | null;
  remember: (identity: string | undefined, model: Remembered, readMs: number, isDownload: boolean) => void;
}

/** `format` is the one that the app asks for, if it does. */
export function recallPart(fileName?: string, format?: string): Recall {
  const recall: Recall = {
    found: null,
    isKnown: async (identity, size) => {
      // A server that packs a file does not always tell its size.
      if (size > 0 && size < LEAST_REMEMBERED) return false;
      recall.found = await recallModel(modelKey(identity, fileName, format));
      return recall.found !== null;
    },
    remember: (identity, model, readMs, isDownload) => {
      if (identity) rememberModel(modelKey(identity, fileName, format), model, readMs, isDownload);
    },
  };
  return recall;
}
