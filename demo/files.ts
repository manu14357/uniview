/** The files someone gave together: an assembly and its parts, or a whole folder. */
export interface FileSet {
  main: File;
  /** By lower-case name, without folders. */
  byName: Map<string, File>;
  /** By name, and of several with that name the one in the folders of `path`. */
  find: (name: string, path: string) => File | undefined;
}

const ASSEMBLY = /\.(sldasm|iam|catproduct|asm(\.\d+)?|prt(\.\d+)?)$/i;
const SCENE = /\.usd[acz]?$/i;
/** Names that studios give the files with a share of a model. */
const SHARE = /(^|[._-])(looks?|mtl|materials?|geo|geom|payload)\.usd[acz]?$/i;

/** Where dropped files are inside the dropped folder. */
const places = new WeakMap<File, string>();
const pathOf = (file: File) => places.get(file) ?? (file.webkitRelativePath || file.name);

const stepsOf = (path: string) =>
  path
    .toLowerCase()
    .split(/[\\/]+/)
    .filter((step) => step && step !== '.' && step !== '..')
    .reverse();

/**
 * The scene that a folder of OpenUSD files is about: the one nearest to the
 * top, and of several the one with the name of its folder or the shortest name.
 */
function mainScene(files: File[]): File {
  const rank = (file: File) => {
    const [name, folder] = stepsOf(pathOf(file));
    return [stepsOf(pathOf(file)).length, SHARE.test(name) ? 1 : 0, name.replace(SCENE, '') === folder ? 0 : 1, name.length];
  };
  return files.reduce((best, file) => {
    const [a, b] = [rank(file), rank(best)];
    const first = a.findIndex((value, i) => value !== b[i]);
    return first >= 0 && a[first] < b[first] ? file : best;
  });
}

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
  const scenes = files.filter((file) => SCENE.test(file.name));
  const isScene = scenes.length > 1 && !files.some((file) => rank(file) > 0);
  const main = isScene ? mainScene(scenes) : files.reduce((best, file) => (rank(file) > rank(best) || (rank(file) === rank(best) && rank(file) > 0 && file.size > best.size) ? file : best));
  const find = (name: string, path: string) => {
    const wanted = stepsOf(path);
    const same = files.filter((file) => file.name.toLowerCase() === name.toLowerCase());
    const inCommon = (file: File) => stepsOf(pathOf(file)).findIndex((step, i) => step !== wanted[i]);
    const score = (file: File) => (inCommon(file) < 0 ? Infinity : inCommon(file));
    return same.length > 1 ? same.reduce((best, file) => (score(file) > score(best) ? file : best)) : byName.get(name.toLowerCase());
  };
  return { main, byName, find };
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
    const file = await new Promise<File>((resolve, reject) => (entry as FileSystemFileEntry).file(resolve, reject));
    places.set(file, entry.fullPath.replace(/^\//, ''));
    return [file];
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
