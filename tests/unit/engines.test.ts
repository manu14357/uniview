import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { builtFrom, ENGINES, sourcesOf } from '../../scripts/engine-sources.mjs';

describe.each(Object.keys(ENGINES))('the %s engine', (name) => {
  it('was built from the present Rust sources', () => {
    expect(builtFrom(name), 'Build it again, see CONTRIBUTING.md').toBe(sourcesOf(name));
  });

  it('names no folder of the computer that built it', () => {
    const engine = readFileSync(join(ENGINES[name].out, `${name}_bg.wasm`), 'latin1');
    expect(/([a-z]:|\/)[\\/]?(users|home)[\\/][\w.-]+/i.exec(engine)?.[0]).toBeUndefined();
  });
});
