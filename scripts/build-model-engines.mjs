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
import { existsSync, readdirSync, statSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..', 'src/renderers/model');
const target = process.env.CARGO_TARGET_DIR ?? resolve(root, 'target');
const toolchain = process.env.UNIVIEW_RUST_TOOLCHAIN;
/** The folder of each format. */
const folders = new Map([
  ...readdirSync(root)
    .filter((name) => name !== 'shared' && existsSync(resolve(root, name, 'rust/Cargo.toml')))
    .map((name) => [name, resolve(root, name)]),
  ['slddrw', resolve(root, '../cad/solidworks')],
]);
const wanted = process.argv.length > 2 ? process.argv.slice(2) : [...folders.keys()];

function run(command, args) {
  console.log(`> ${command} ${args.join(' ')}`);
  execFileSync(command, args, { cwd: root, stdio: 'inherit' });
}

for (const name of wanted) {
  const folder = folders.get(name);
  if (!folder) throw new Error(`No format "${name}". Known: ${[...folders.keys()].join(', ')}`);
  run('cargo', [
    ...(toolchain ? [`+${toolchain}`] : []),
    ...['build', '--release', '--target', 'wasm32-unknown-unknown', '-p', `uniview-${name}`],
  ]);
  const out = resolve(folder, 'engine');
  run('wasm-bindgen', [
    ...['--target', 'web', '--out-dir', out, '--out-name', name],
    ...['--remove-name-section', '--remove-producers-section'],
    resolve(target, `wasm32-unknown-unknown/release/uniview_${name}.wasm`),
  ]);
  const size = statSync(resolve(out, `${name}_bg.wasm`)).size;
  console.log(`${name}: ${(size / 1024 / 1024).toFixed(2)} MB`);
}
