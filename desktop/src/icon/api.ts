import { invoke } from '@tauri-apps/api/core';

export const iconApi = {
  /** The icon that the system has for a file, as a PNG; nothing when there is none. Of a name alone only the ending counts. */
  icon: async (path: string, size: number) => invoke<ArrayBuffer>('file_icon', { path, size }),
  /** Whether a folder is one thing for the system, such as a program on a Mac. */
  isPackage: async (path: string) => invoke<boolean>('is_package', { path }),
  /** Where a shortcut leads to, if that is a file or folder that is there. */
  target: async (path: string) => invoke<{ path: string; isFolder: boolean } | null>('shortcut_target', { path }),
};
