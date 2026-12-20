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
    const { doc, page } = methods.open(warmUpFile(), 'xlsx', 0, { width: 1600, height: 900 });
    methods.tiles(doc, page.index, [64, 0], 0);
    methods.close(doc);
  },
});
