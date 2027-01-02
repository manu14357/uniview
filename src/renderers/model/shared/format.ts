import type { SupportedFormat } from '../../../core/types';
import type { ModelScene } from './protocol';

/** What {@link Gather} is given to get the other files with. */
export interface GatherTools {
  /** The bytes of a file by the path that the scene names, or null if it is not there. */
  read: (path: string) => Promise<ArrayBuffer | null>;
  open: (bytes: ArrayBuffer) => Promise<ModelScene>;
  onProgress?: (done: number, known: number) => void;
}

/**
 * Reads a file again together with the others that it names. Gives the scene,
 * and the paths of all files that were asked for. `name` and `own` are the
 * file itself.
 */
export type Gather = (
  scene: ModelScene,
  name: string,
  own: ArrayBuffer,
  tools: GatherTools,
) => Promise<{ scene: ModelScene; asked: ReadonlySet<string> }>;

/** What the folder of a 3D format tells the rest of UniView about it. */
export interface ModelFormat {
  /** Folder and engine name. */
  engine: string;
  /**
   * A second, larger engine for files that only hold the exact shape and no
   * display mesh. It is loaded when the first one asks for it.
   */
  exact?: string;
  /** Formats with their file extensions, lower case and without the dot. */
  extensions: Partial<Record<SupportedFormat, string[]>>;
  mime?: Record<string, SupportedFormat>;
  /**
   * The format of a file that starts with these bytes, or null. Also tells
   * readers apart that share an extension.
   */
  detect?: (head: Uint8Array, ascii: string) => SupportedFormat | null;
  /**
   * Matches the names of the streams, or of the files in an archive, that the
   * engine reads, with their folders. Of a large file only those are given to it.
   */
  needs?: RegExp;
  /** For a format whose files add to one another, and do not just hold parts of their own. */
  gather?: () => Promise<Gather>;
}
