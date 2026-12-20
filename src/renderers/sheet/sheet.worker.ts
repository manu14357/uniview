/// <reference lib="webworker" />
import { TextMeasurer } from '../office/text/measure';
import { serveEngine } from '../shared/engineServe';
import init, { Engine } from './engine/sheet';
import { engineMethods } from './engineMethods';
import type { SheetApi } from './protocol';
import { warmUpFile } from './warmUp';

let engine: Engine;

const methods = engineMethods(() => engine);

serveEngine<SheetApi>({
  load: async (wasmUrl) => {
    await init({ module_or_path: wasmUrl });
    engine = new Engine(new TextMeasurer());
  },
  methods,
  warmUp() {
    // The page numbers its files from 1.
    const { page } = methods.open(0, warmUpFile(), 'xlsx', 0, { width: 1600, height: 900 });
    methods.tiles(0, page.index, [64, 0], 0);
    methods.close(0);
  },
});
