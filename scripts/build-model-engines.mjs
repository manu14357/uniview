#!/usr/bin/env node
/**
 * Build the engines of the 3D viewer (src/renderers/model/<format>/rust) to
 * WebAssembly, each into the `engine` folder of its format. Those for
 * SolidWorks and Inventor drawings (src/renderers/cad) are built with them:
 * they read their files with the code for parts of these programs.
 *
 *   node scripts/build-model-engines.mjs            all formats
 *   node scripts/build-model-engines.mjs step nx    only these
 *
 * Needs the same tools as scripts/build-engine.mjs, and takes the same
 * UNIVIEW_RUST_TOOLCHAIN. CARGO_BUILD_JOBS limits the memory it uses.
 */
import { execFileSync } from 'node:child_process';
import { statSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { cargoEnv, ENGINES, noteSources, sourcesOf } from './engine-sources.mjs';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..', 'src/renderers/model');
const toolchain = process.env.UNIVIEW_RUST_TOOLCHAIN;
const formats = Object.keys(ENGINES).filter(
  (name) => name === 'slddrw' || name === 'idw' || dirname(dirname(ENGINES[name].out)) === root,
);
/** The folder of the workspace that an engine is in. */
const workspaceOf = (name) => (name === 'idw' ? ENGINES.idw.crate : root);
const wanted = process.argv.length > 2 ? process.argv.slice(2) : formats;

function run(command, args, cwd) {
  console.log(`> ${command} ${args.join(' ')}`);
  execFileSync(command, args, { cwd, stdio: 'inherit', env: cargoEnv() });
}

for (const name of wanted) {
  if (!formats.includes(name)) throw new Error(`No format "${name}". Known: ${formats.join(', ')}`);
  const sources = sourcesOf(name);
  const workspace = workspaceOf(name);
  const target = process.env.CARGO_TARGET_DIR ?? resolve(workspace, 'target');
  const cargo = ['build', '--release', '--target', 'wasm32-unknown-unknown', '-p', `uniview-${name}`];
  run('cargo', [...(toolchain ? [`+${toolchain}`] : []), ...cargo], workspace);
  const { out } = ENGINES[name];
  const bindgen = [
    ...['--target', 'web', '--out-dir', out, '--out-name', name],
    ...['--remove-name-section', '--remove-producers-section'],
    resolve(target, `wasm32-unknown-unknown/release/uniview_${name}.wasm`),
  ];
  run('wasm-bindgen', bindgen, workspace);
  noteSources(name, sources);
  const size = statSync(resolve(out, `${name}_bg.wasm`)).size;
  console.log(`${name}: ${(size / 1024 / 1024).toFixed(2)} MB`);
}
