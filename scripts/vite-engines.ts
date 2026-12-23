import { createHash } from 'node:crypto';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { basename, dirname, resolve } from 'node:path';
import type { Plugin } from 'vite';

/** Files that hand an engine's URL to a worker. */
const CLIENT = /\/src\/renderers\/(cad\/cadClient|model\/engineUrls|[\w-]+\/engineUrl)\.ts$/;
const ENGINE_URL = /new URL\('(\.\/[\w/-]+_bg\.wasm)', import\.meta\.url\)/g;
const LOADER = /\/src\/renderers\/[\w/-]+\/engine\/\w+\.js$/;
const LOADER_DEFAULT = /new URL\('\w+_bg\.wasm', import\.meta\.url\)/;

/**
 * Ship the WebAssembly engines as `<name>_bg.wasm` next to the library chunks.
 *
 * Library mode inlines every `new URL(..., import.meta.url)` asset as base64,
 * which would put the engines into the main chunk and again into the workers.
 * The clients' URLs become emitted files instead, and the default of the
 * wasm-bindgen loaders is dropped: the workers always pass a URL.
 */
export function engineAssets(): Plugin {
  return {
    name: 'uniview:engine-assets',
    enforce: 'pre',
    apply: 'build',
    transform(code, id) {
      const file = id.replace(/\\/g, '/');
      if (CLIENT.test(file)) {
        let found = 0;
        const changed = code.replace(ENGINE_URL, (_, path: string) => {
          found++;
          const source = readFileSync(resolve(dirname(id), path));
          const ref = this.emitFile({ type: 'asset', fileName: basename(path), source });
          // Some bundlers, such as those of Next.js, make a path of it, without the site.
          return `new URL(import.meta.ROLLUP_FILE_URL_${ref}, location.href)`;
        });
        if (!found) this.error(`${basename(file)} no longer builds its engine URL as expected`);
        return { code: changed, map: null };
      }
      if (LOADER.test(file) && LOADER_DEFAULT.test(code)) {
        const fallback = "(() => { throw new Error('The engine URL is required'); })()";
        return { code: code.replace(LOADER_DEFAULT, fallback), map: null };
      }
      return null;
    },
  };
}

/**
 * A short name for the present state of the 3D engines. Models that the browser
 * remembers are read again once it changes.
 */
export function modelEngineStamp(): string {
  const hash = createHash('sha256');
  const models = resolve(import.meta.dirname, '../src/renderers/model');
  for (const name of readdirSync(models).sort()) {
    const engine = resolve(models, name, `engine/${name}_bg.wasm`);
    if (existsSync(engine)) hash.update(readFileSync(engine));
  }
  return JSON.stringify(hash.digest('hex').slice(0, 16));
}

/** The version of the package, for reports of problems. */
export function packageVersion(): string {
  const { version } = JSON.parse(readFileSync(resolve(import.meta.dirname, '../package.json'), 'utf8')) as { version: string };
  return JSON.stringify(version);
}

/** A worker's address as Vite writes it: found relative to the chunk, and then once more. */
const WORKER_URL = /(""\s*\+\s*new URL\("assets\/[\w.-]+\.js",\s*import\.meta\.url\)\.href,\s*)import\.meta\.url/g;

/**
 * Let the page find the workers in apps whose bundler gives them a path of
 * its own and replaces `import.meta.url` with the `file:` address of the
 * package, as Next.js does. Together the two made a `file:` address.
 */
export function workersInAnyApp(): Plugin {
  return {
    name: 'uniview:workers-in-any-app',
    apply: 'build',
    generateBundle({ format }, bundle) {
      if (format !== 'es') return;
      let found = 0;
      for (const chunk of Object.values(bundle)) {
        if (chunk.type !== 'chunk') continue;
        chunk.code = chunk.code.replace(WORKER_URL, (_, start: string) => {
          found++;
          return `${start}location.href`;
        });
      }
      if (!found) this.error('Vite no longer writes the addresses of workers as expected');
    },
  };
}

const RELATIVE_IMPORT = /\bimport\s*\(\s*["'`]\.|\b(?:from|import)\s*["']\./;

/** Stop the library build when a worker needs other files, which apps would not get. */
export function completeWorkers(): Plugin {
  return {
    name: 'uniview:complete-workers',
    apply: 'build',
    writeBundle({ dir }) {
      const assets = resolve(dir ?? 'dist', 'assets');
      const workers = readdirSync(assets).filter((name) => /\.worker-[\w-]+\.js$/.test(name));
      if (!workers.length) this.error('No workers were built');
      for (const name of workers) {
        if (RELATIVE_IMPORT.test(readFileSync(resolve(assets, name), 'utf8'))) this.error(`${name} imports another file`);
      }
    },
  };
}
