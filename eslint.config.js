import js from '@eslint/js';
import globals from 'globals';
import reactHooks from 'eslint-plugin-react-hooks';
import tseslint from 'typescript-eslint';

export default tseslint.config(
  {
    ignores: ['dist', 'docs', 'coverage', 'test-results', 'playwright-report', 'cad-engine/target', 'src/renderers/**/engine', 'src/renderers/model/target', 'src/renderers/target', 'src/renderers/pdf/rust/target', 'src/renderers/pdf/pagerust', '.worktrees', 'desktop/dist', 'desktop/src-tauri'],
  },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  {
    files: ['**/*.{ts,tsx}'],
    plugins: { 'react-hooks': reactHooks },
    rules: {
      ...reactHooks.configs.recommended.rules,
      '@typescript-eslint/no-unused-vars': ['error', { argsIgnorePattern: '^_', varsIgnorePattern: '^_' }],
      '@typescript-eslint/no-non-null-assertion': 'off',
    },
  },
  {
    files: ['scripts/**/*.mjs', 'src/renderers/**/*.mjs', '*.config.{js,ts}', 'tests/**/*.ts'],
    languageOptions: { globals: globals.node },
  },
  {
    files: ['site/assets/*.js'],
    languageOptions: { globals: globals.browser },
  },
);
