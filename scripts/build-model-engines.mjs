#!/usr/bin/env node
/**
 * Build the engines of the 3D viewer (src/renderers/model/<format>/rust) to
 * WebAssembly, each into the `engine` folder of its format. The one for
 * SolidWorks drawings (src/renderers/cad/solidworks) is built with them: it
 * reads its files with the code for SolidWorks parts.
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
const target = process.env.CARGO_TARGET_DIR ?? resolve(root, 'target');
const toolchain = process.env.UNIVIEW_RUST_TOOLCHAIN;
const formats = Object.keys(ENGINES).filter((name) => name === 'slddrw' || dirname(dirname(ENGINES[name].out)) === root);
const wanted = process.argv.length > 2 ? process.argv.slice(2) : formats;

function run(command, args) {
  console.log(`> ${command} ${args.join(' ')}`);
  execFileSync(command, args, { cwd: root, stdio: 'inherit', env: cargoEnv() });
}

for (const name of wanted) {
  if (!formats.includes(name)) throw new Error(`No format "${name}". Known: ${formats.join(', ')}`);
  const sources = sourcesOf(name);
  run('cargo', [
    ...(toolchain ? [`+${toolchain}`] : []),
    ...['build', '--release', '--target', 'wasm32-unknown-unknown', '-p', `uniview-${name}`],
  ]);
  const { out } = ENGINES[name];
  run('wasm-bindgen', [
    ...['--target', 'web', '--out-dir', out, '--out-name', name],
    ...['--remove-name-section', '--remove-producers-section'],
    resolve(target, `wasm32-unknown-unknown/release/uniview_${name}.wasm`),
  ]);
  noteSources(name, sources);
  const size = statSync(resolve(out, `${name}_bg.wasm`)).size;
  console.log(`${name}: ${(size / 1024 / 1024).toFixed(2)} MB`);
}
