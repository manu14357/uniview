#!/usr/bin/env node
/**
 * Build the CAD engine (cad-engine/, Rust) to WebAssembly and generate its
 * JavaScript bindings into src/renderers/cad/engine/.
 *
 * Requirements:
 *   rustup target add wasm32-unknown-unknown
 *   cargo install wasm-bindgen-cli --version 0.2.121
 *
 * Set UNIVIEW_RUST_TOOLCHAIN to pick a toolchain, for example
 * "stable-x86_64-pc-windows-gnu" on Windows machines without MSVC.
 */
import { execFileSync } from 'node:child_process';
import { statSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { cargoEnv, noteSources, sourcesOf } from './engine-sources.mjs';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const crate = resolve(root, 'cad-engine');
const outDir = resolve(root, 'src/renderers/cad/engine');
const toolchain = process.env.UNIVIEW_RUST_TOOLCHAIN;

const sources = sourcesOf('cad_engine');

function run(command, args, cwd) {
  console.log(`> ${command} ${args.join(' ')}`);
  execFileSync(command, args, { cwd, stdio: 'inherit', env: cargoEnv() });
}

run(
  'cargo',
  [...(toolchain ? [`+${toolchain}`] : []), 'build', '--release', '--target', 'wasm32-unknown-unknown'],
  crate,
);

const wasm = resolve(crate, 'target/wasm32-unknown-unknown/release/uniview_cad_engine.wasm');
run(
  'wasm-bindgen',
  [
    ...['--target', 'web', '--out-dir', outDir, '--out-name', 'cad_engine'],
    // Function names are only for debugging, and half a megabyte.
    ...['--remove-name-section', '--remove-producers-section'],
    wasm,
  ],
  root,
);

noteSources('cad_engine', sources);

const size = statSync(resolve(outDir, 'cad_engine_bg.wasm')).size;
console.log(`CAD engine built: ${(size / 1024 / 1024).toFixed(2)} MB`);
