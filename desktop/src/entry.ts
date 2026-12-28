/** A file or folder, as src-tauri/src/folders.rs gives it. */
export interface Entry {
  name: string;
  path: string;
  isFolder: boolean;
  size: number;
  /** In milliseconds since 1970. */
  modified: number;
}
