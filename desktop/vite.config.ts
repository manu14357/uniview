import { resolve } from 'node:path';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';
import { modelEngineStamp, packageVersion } from '../scripts/vite-engines';

const root = import.meta.dirname;

// The page of the app. It has the viewer from its sources, not from npm.
export default defineConfig({
  root,
  plugins: [react()],
  define: { __MODEL_ENGINES__: modelEngineStamp(), __UNIVIEW_VERSION__: packageVersion() },
  publicDir: false,
  clearScreen: false,
  server: { port: 1420, strictPort: true, fs: { allow: [resolve(root, '..')] }, watch: { ignored: ['**/src-tauri/**'] } },
  build: { outDir: 'dist', emptyOutDir: true, target: 'es2022', chunkSizeWarningLimit: 1500 },
  worker: { format: 'es' },
});
