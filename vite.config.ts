import { resolve } from 'node:path';
import react from '@vitejs/plugin-react';
import dts from 'vite-plugin-dts';
import { defineConfig } from 'vitest/config';
import { completeWorkers, engineAssets, modelEngineStamp, packageVersion, workersInAnyApp } from './scripts/vite-engines';

const root = import.meta.dirname;

// Library build: dist/uniview.js (ESM), dist/uniview.cjs, dist/uniview.css,
// with workers and the CAD engine emitted as separate files.
export default defineConfig({
  plugins: [
    react(),
    engineAssets(),
    completeWorkers(),
    workersInAnyApp(),
    dts({
      tsconfigPath: resolve(root, 'tsconfig.json'),
      include: ['src'],
      exclude: ['src/**/*.test.ts', 'src/renderers/**/engine/*.js'],
      entryRoot: 'src',
    }),
  ],
  // Workers and the engine are found relative to the chunk that loads them,
  // wherever the consumer's bundler puts the package.
  base: './',
  define: { __MODEL_ENGINES__: modelEngineStamp(), __UNIVIEW_VERSION__: packageVersion() },
  build: {
    lib: {
      entry: resolve(root, 'src/index.ts'),
      formats: ['es', 'cjs'],
      fileName: (format) => (format === 'es' ? 'uniview.js' : 'uniview.cjs'),
      cssFileName: 'uniview',
    },
    rollupOptions: {
      external: ['react', 'react-dom', 'react/jsx-runtime', 'react-dom/client'],
      // require('univiewer') gives { UniView, default: UniView, ... }.
      output: {
        exports: 'named',
        // The viewer runs in the browser: Next.js needs this to use it in a page.
        banner: (chunk) => (chunk.isEntry ? "'use client';" : ''),
      },
    },
    // Keep the engines and the workers as files, not base64.
    assetsInlineLimit: 0,
    target: 'es2022',
    sourcemap: true,
  },
  worker: {
    format: 'es',
    plugins: () => [engineAssets()],
    // A consumer's bundler copies a worker as one file and does not follow its
    // imports, so every worker has to be complete.
    rollupOptions: { output: { inlineDynamicImports: true } },
  },
  test: {
    include: ['tests/unit/**/*.test.{ts,tsx}'],
    environment: 'node',
    // The desktop app has packages of its own, which are not there when only the library was installed.
    alias: [{ find: /^@tauri-apps\/api\/.*$/, replacement: resolve(root, 'tests/unit/support/tauri.ts') }],
  },
});
