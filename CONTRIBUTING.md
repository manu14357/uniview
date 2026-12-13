# Contributing to UniView

Thank you for your interest in contributing to UniView! This guide will help you get started.

## Getting Started

1. **Fork** the repository on GitHub
2. **Clone** your fork locally:
   ```bash
   git clone https://github.com/<your-username>/uniview.git
   cd uniview
   ```
3. **Install** dependencies:
   ```bash
   npm install
   ```
4. **Create a branch** for your work:
   ```bash
   git checkout -b feat/your-feature-name
   ```

## Development

Start the demo dev server:

```bash
npm run dev
```

This runs the demo app at `http://localhost:3000` with hot reload.

### Project Structure

- `src/core/` — the `UniView` component, format detection, loading, types
- `src/renderers/` — one renderer per format family: `cad`, `pdf`, `docx`, `sheet`, `image`, `email`, `text`
- `src/ui/` — toolbar, loading and error panels, icons
- `src/utils/` — sanitising, text decoding, downloads
- `cad-engine/` — the Rust bridge to acadrust, built to WebAssembly with `npm run build:engine`
- `demo/` — the demo site
- `tests/unit/` — Vitest tests; `tests/e2e/` — Playwright tests

## Code Style

- **TypeScript strict mode** — no `any`; type every value
- **Prettier** for formatting — run `npm run format`
- **ESLint** for linting — run `npm run lint`
- Renderers are lazy-loaded with `React.lazy()`, one chunk per format family
- Heavy parsing (CAD, PDF, spreadsheets) runs in Web Workers
- Styles are plain CSS scoped under `.uv-root` in `src/styles.css`, themed with `--uv-*` variables

## Branch Naming

| Prefix | Use Case |
|--------|----------|
| `feat/` | New feature |
| `fix/` | Bug fix |
| `docs/` | Documentation only |
| `refactor/` | Code refactoring |
| `test/` | Adding or updating tests |

## Commit Messages

Use clear, descriptive commit messages:

```
feat: add STEP file renderer plugin
fix: resolve DWG layer toggle crash on empty layers
docs: update props table with new annotations options
```

## Pull Requests

1. Ensure your code passes linting and type checking:
   ```bash
   npm run lint
   npx tsc --noEmit
   ```
2. Add or update tests for your changes
3. Update documentation if you changed the public API
4. Keep PRs focused â€” one feature or fix per PR
5. Fill out the PR description explaining what changed and why

## Adding a New Renderer

To add support for a new file format:

1. Add the format to `SupportedFormat` in `src/core/types.ts`
2. Map it to a family, extensions and MIME types in `src/core/formats.ts`
3. For a new family, create `src/renderers/<family>/` with a component taking
   `RendererProps`, and add it to the lazy renderer table in `src/core/UniView.tsx`
4. Add a unit test, and a sample to the demo if it helps
5. Update the README

## Reporting Issues

- Check existing issues before opening a new one
- Include browser, OS, and UniView version
- For rendering bugs, include the file format and a minimal reproduction
- For CAD issues, note whether the file is DWG or DXF and the AutoCAD version

## License

By contributing, you agree that your contributions will be licensed under the [MIT License](LICENSE).
