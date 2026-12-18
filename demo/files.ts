/** The files someone gave together: an assembly and its parts, or a whole folder. */
export interface FileSet {
  main: File;
  /** By lower-case name, without folders. */
  byName: Map<string, File>;
}

const ASSEMBLY = /\.(sldasm|iam|catproduct|asm(\.\d+)?|prt(\.\d+)?)$/i;

/** Picks the file to show: the largest assembly, or else the first file. */
export function fileSet(files: File[]): FileSet | null {
  if (!files.length) return null;
  const byName = new Map(files.map((file) => [file.name.toLowerCase(), file]));
  // Creo saves "bolt.prt" as "bolt.prt.1", "bolt.prt.2" and so on, and the last one counts.
  const version = (file: File) => Number(/\.(?:prt|asm)\.(\d+)$/i.exec(file.name)?.[1] ?? 0);
  for (const file of [...files].sort((a, b) => version(b) - version(a))) {
    const name = file.name.toLowerCase().replace(/(\.(?:prt|asm))\.\d+$/, '$1');
    if (!byName.has(name)) byName.set(name, file);
  }
  const rank = (file: File) => (ASSEMBLY.test(file.name) ? (/\.prt/i.test(file.name) ? 1 : 2) : 0);
  const main = files.reduce((best, file) => (rank(file) > rank(best) || (rank(file) === rank(best) && rank(file) > 0 && file.size > best.size) ? file : best));
  return { main, byName };
}

/** Every dropped file, those inside dropped folders too. */
export async function droppedFiles(transfer: DataTransfer): Promise<File[]> {
  // The browser empties the transfer after the event: read all entries first.
  const entries = [...transfer.items].map((item) => (item.kind === 'file' ? item.webkitGetAsEntry() : null));
  if (entries.every((entry) => !entry?.isDirectory)) return [...transfer.files];
  const files = await Promise.all(entries.filter((entry) => entry !== null).map(filesOf));
  return files.flat();
}

async function filesOf(entry: FileSystemEntry): Promise<File[]> {
  if (entry.isFile) {
    return [await new Promise<File>((resolve, reject) => (entry as FileSystemFileEntry).file(resolve, reject))];
  }
  const reader = (entry as FileSystemDirectoryEntry).createReader();
  const files: File[] = [];
  // A folder is given in parts; an empty one is the end.
  for (;;) {
    const part = await new Promise<FileSystemEntry[]>((resolve, reject) => reader.readEntries(resolve, reject));
    if (!part.length) return files;
    files.push(...(await Promise.all(part.map(filesOf))).flat());
  }
}
