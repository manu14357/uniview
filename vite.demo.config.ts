import { resolve } from 'node:path';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';
import { modelEngineStamp, packageVersion } from './scripts/vite-engines';
import { localFiles } from './scripts/vite-local-files';

const root = import.meta.dirname;

// The demo site, published to GitHub Pages under /uniview/demo/.
export default defineConfig({
  // On the dev server, assemblies read their parts from the paths they store.
  plugins: [react(), localFiles()],

  root: resolve(root, 'demo'),
  base: process.env.DEMO_BASE ?? './',
  define: { __MODEL_ENGINES__: modelEngineStamp(), __UNIVIEW_VERSION__: packageVersion() },
  publicDir: resolve(root, 'demo/public'),
  server: {
    port: 3000,
    fs: { allow: [root] },
  },
  build: {
    outDir: resolve(root, 'docs/demo'),
    emptyOutDir: true,
    target: 'es2022',
    chunkSizeWarningLimit: 1500,
  },
  worker: {
    format: 'es',
  },
});
