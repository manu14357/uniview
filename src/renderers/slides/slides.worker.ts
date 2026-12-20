/// <reference lib="webworker" />
import { serveEngine } from '../shared/engineServe';
import init from './engine/slides.js';
import type { SlidesApi } from './protocol';
import { slidesMethods, warmUp } from './slidesMethods';

serveEngine<SlidesApi>({
  load: (wasmUrl) => init({ module_or_path: wasmUrl }),
  methods: slidesMethods,
  warmUp,
});
