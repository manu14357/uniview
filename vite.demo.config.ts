import { resolve } from 'node:path';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

const root = import.meta.dirname;

// The demo site, published to GitHub Pages under /uniview/demo/.
export default defineConfig({
  plugins: [react()],
  root: resolve(root, 'demo'),
  base: process.env.DEMO_BASE ?? './',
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
