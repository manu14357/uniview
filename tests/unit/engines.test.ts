import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { builtFrom, ENGINES, sourcesOf } from '../../scripts/engine-sources.mjs';

const USER_FOLDER = /[:\\/][\\/]*(users|home)[\\/]+[\w.-]/i;

describe.each(Object.keys(ENGINES))('the %s engine', (name) => {
  it('was built from the present Rust sources', () => {
    expect(builtFrom(name), 'Build it again, see CONTRIBUTING.md').toBe(sourcesOf(name));
  });

  it('names no folder of the computer that built it', () => {
    const { out } = ENGINES[name];
    // Not the path itself: it has the name of a person, and test reports are public.
    const files = readdirSync(out).filter((file) => USER_FOLDER.test(readFileSync(join(out, file), 'latin1')));
    expect(files, 'They hold the path of a user folder. Build the engine with its script, see cargoEnv in scripts/engine-sources.mjs').toEqual([]);
  });
});

it('knows the folders of users on every system', () => {
  const paths = ['C:\\Users\\someone\\.cargo', 'c:/users/someone/x', 'C:\\\\Users\\\\someone', '/c/Users/someone', '/Users/someone/.cargo', '/home/someone/.rustup'];
  expect(paths.filter((path) => !USER_FOLDER.test(`\0at ${path}\0`))).toEqual([]);
  const others = ['/rustc/0123/library/core/src/str/mod.rs', '/cargo\\registry\\src', '/uniview/src/lib.rs', '~/x', 'users/drive', 'home page/'];
  expect(others.filter((path) => USER_FOLDER.test(path))).toEqual([]);
});
