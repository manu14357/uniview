/**
 * What the build scripts of the engines have in common: how the compiler is
 * called, and a note of the Rust sources that an engine was built from.
 * tests/unit/engines.test.ts compares that note with the sources.
 */
import { createHash } from 'node:crypto';
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const renderers = resolve(root, 'src/renderers');
const models = resolve(renderers, 'model');

/** The folder of each 3D format. Packages that only others use are not built into an engine. */
const modelFolders = readdirSync(models).filter((name) => {
  const manifest = resolve(models, name, 'rust/Cargo.toml');
  return existsSync(manifest) && readFileSync(manifest, 'utf8').includes('cdylib');
});

/** Every engine: the folder of its Rust package, and the one it is built into. */
export const ENGINES = {
  cad_engine: { crate: resolve(root, 'cad-engine'), out: resolve(renderers, 'cad/engine') },
  slddrw: { crate: resolve(renderers, 'cad/solidworks/rust'), out: resolve(renderers, 'cad/solidworks/engine') },
  idw: { crate: resolve(renderers, 'cad/inventor/rust'), out: resolve(renderers, 'cad/inventor/engine') },
  tiff: { crate: resolve(renderers, 'image/rust'), out: resolve(renderers, 'image/engine') },
  ...Object.fromEntries(
    [
      ...['pdf', 'sheet', 'slides', 'word', 'email'].map((name) => [name, resolve(renderers, name)]),
      ...modelFolders.map((name) => [name, resolve(models, name)]),
    ].map(([name, folder]) => [name, { crate: resolve(folder, 'rust'), out: resolve(folder, 'engine') }]),
  ),
};

/**
 * The environment for cargo. Panic messages name the source file; these
 * folders of the computer that builds are not to be part of an engine.
 */
export function cargoEnv(flags = []) {
  const { CARGO_HOME, CARGO_TARGET_DIR, RUSTUP_HOME } = process.env;
  const folders = [
    [homedir(), '~'],
    [RUSTUP_HOME ?? resolve(homedir(), '.rustup'), '/rustup'],
    [CARGO_HOME ?? resolve(homedir(), '.cargo'), '/cargo'],
    [root, '/uniview'],
    // Build scripts of packages write sources there. The last one that fits counts.
    ...(CARGO_TARGET_DIR ? [[resolve(CARGO_TARGET_DIR), '/target']] : []),
  ];
  const remap = folders.map(([from, to]) => `--remap-path-prefix=${from}=${to}`);
  return { ...process.env, CARGO_ENCODED_RUSTFLAGS: [...flags, ...remap].join('\x1f') };
}

const readText = (file) => readFileSync(file, 'utf8').replace(/\r\n/g, '\n');
const LOCAL = /^([\w-]+)\s*=\s*\{[^}]*\bpath\s*=\s*"([^"]+)"/gm;
const SHARED = /^([\w-]+)(?:\.workspace\s*=\s*true|\s*=\s*\{[^}]*\bworkspace\s*=\s*true)/gm;

/** The folder of the workspace that a package is in, which has the lock file. */
function workspaceOf(crate) {
  for (let folder = crate; ; folder = dirname(folder)) {
    const manifest = resolve(folder, 'Cargo.toml');
    if (existsSync(manifest) && /^\[workspace\]/m.test(readText(manifest))) return folder;
    if (folder === root) return crate;
  }
}

/** The package and all packages of this repository that it needs. */
function cratesOf(crate, found = new Set()) {
  if (found.has(crate)) return found;
  found.add(crate);
  const workspace = workspaceOf(crate);
  const shared = new Map([...readText(resolve(workspace, 'Cargo.toml')).matchAll(LOCAL)].map(([, name, path]) => [name, path]));
  const manifest = readText(resolve(crate, 'Cargo.toml')).replace(/^\[dev-dependencies\]\n(?:(?!\[).*\n?)*/m, '');
  for (const [, , path] of manifest.matchAll(LOCAL)) cratesOf(resolve(crate, path), found);
  for (const [, name] of manifest.matchAll(SHARED)) {
    if (shared.has(name)) cratesOf(resolve(workspace, shared.get(name)), found);
  }
  return found;
}

/** Not part of an engine. */
const LEFT_OUT = new Set(['target', 'tests', 'examples', 'benches', '.cargo', '.gitignore']);
const IS_TEXT = /\.(rs|toml|lock|txt|dxf)$/;

function filesIn(folder) {
  return readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
    if (LEFT_OUT.has(entry.name) || entry.name.endsWith('.md')) return [];
    const path = resolve(folder, entry.name);
    return entry.isDirectory() ? filesIn(path) : [path];
  });
}

const USED = /(?:#\[path\s*=\s*|\binclude(?:_str|_bytes)?!\()"([^"]+)"/g;

/** Adds a file, and those that it takes from the folders of other packages. */
function addFile(file, files) {
  if (files.has(file) || !existsSync(file)) return;
  files.add(file);
  if (!file.endsWith('.rs')) return;
  for (const [, path] of readText(file).matchAll(USED)) addFile(resolve(dirname(file), path), files);
}

/** Stands for the sources of an engine: it changes with any of them. */
export function sourcesOf(name) {
  const files = new Set();
  for (const crate of cratesOf(ENGINES[name].crate)) {
    for (const file of filesIn(crate)) addFile(file, files);
    files.add(resolve(workspaceOf(crate), 'Cargo.toml'));
  }
  files.add(resolve(workspaceOf(ENGINES[name].crate), 'Cargo.lock'));
  const hash = createHash('sha256');
  const nameOf = (file) => relative(root, file).replace(/\\/g, '/');
  for (const file of [...files].sort((a, b) => (nameOf(a) < nameOf(b) ? -1 : 1))) {
    hash.update(`${nameOf(file)}\0`).update(IS_TEXT.test(file) ? readText(file) : readFileSync(file));
  }
  return hash.digest('hex');
}

const noteOf = (name) => resolve(ENGINES[name].out, 'sources.sha256');

/** The sources that the committed engine was built from. */
export const builtFrom = (name) => (existsSync(noteOf(name)) ? readText(noteOf(name)).trim() : '');

/** Call it after an engine was built. */
export const noteSources = (name, sources) => writeFileSync(noteOf(name), `${sources}\n`);
