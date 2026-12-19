#!/usr/bin/env node
/**
 * Build the document engines (src/renderers/<viewer>/rust) to WebAssembly,
 * each into the `engine` folder of its viewer.
 *
 *   node scripts/build-document-engines.mjs              all of them
 *   node scripts/build-document-engines.mjs sheet word   only these
 *
 * Needs the same tools as scripts/build-engine.mjs, and takes the same
 * UNIVIEW_RUST_TOOLCHAIN. CARGO_BUILD_JOBS limits the memory it uses.
 */
import { execFileSync } from 'node:child_process';
import { statSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const renderers = resolve(dirname(fileURLToPath(import.meta.url)), '..', 'src/renderers');
const toolchain = process.env.UNIVIEW_RUST_TOOLCHAIN;

/** Engine name: viewer folder, and the folder of its workspace when it has its own. */
const ENGINES = {
  pdf: { folder: 'pdf', workspace: 'pdf/rust' },
  sheet: { folder: 'sheet' },
  slides: { folder: 'slides' },
  word: { folder: 'word' },
  email: { folder: 'email' },
  tiff: { folder: 'image' },
};
const wanted = process.argv.length > 2 ? process.argv.slice(2) : Object.keys(ENGINES);

function run(command, args, cwd) {
  console.log(`> ${command} ${args.join(' ')}`);
  // Every browser UniView supports has the 128-bit vector instructions.
  const env = { ...process.env, CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS: '-C target-feature=+simd128' };
  execFileSync(command, args, { cwd, stdio: 'inherit', env });
}

for (const name of wanted) {
  const engine = ENGINES[name];
  if (!engine) throw new Error(`No engine "${name}". Known: ${Object.keys(ENGINES).join(', ')}`);
  const workspace = resolve(renderers, engine.workspace ?? '.');
  run(
    'cargo',
    [
      ...(toolchain ? [`+${toolchain}`] : []),
      ...['build', '--release', '--target', 'wasm32-unknown-unknown', '-p', `uniview-${name}`],
    ],
    workspace,
  );
  const out = resolve(renderers, engine.folder, 'engine');
  const target = process.env.CARGO_TARGET_DIR ?? resolve(workspace, 'target');
  run(
    'wasm-bindgen',
    [
      ...['--target', 'web', '--out-dir', out, '--out-name', name],
      ...['--remove-name-section', '--remove-producers-section'],
      resolve(target, `wasm32-unknown-unknown/release/uniview_${name}.wasm`),
    ],
    workspace,
  );
  const size = statSync(resolve(out, `${name}_bg.wasm`)).size;
  console.log(`${name}: ${(size / 1024 / 1024).toFixed(2)} MB`);
}
