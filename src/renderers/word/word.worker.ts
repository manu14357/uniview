/// <reference lib="webworker" />
import { serveEngine } from '../shared/engineServe';
import init from './engine/word.js';
import type { WordApi } from './protocol';
import { warmUpWord, wordMethods } from './wordMethods';

serveEngine<WordApi>({
  load: (wasmUrl) => init({ module_or_path: wasmUrl }),
  methods: wordMethods,
  warmUp: warmUpWord,
});
