/** A file or folder, as src-tauri/src/item.rs gives it. */
export interface Entry {
  name: string;
  path: string;
  isFolder: boolean;
  size: number;
  /** In milliseconds since 1970. */
  modified: number;
  created?: number;
  isHidden?: boolean;
  isLink?: boolean;
  isReadOnly?: boolean;
  /** Its content is only in the cloud: to read it downloads it. */
  isOnline?: boolean;
}
