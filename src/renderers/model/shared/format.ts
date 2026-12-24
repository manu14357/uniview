import type { SupportedFormat } from '../../../core/types';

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
}
