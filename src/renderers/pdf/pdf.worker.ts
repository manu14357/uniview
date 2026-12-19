/// <reference lib="webworker" />
import { serveEngine } from '../shared/engineServe';
import init from './engine/pdf.js';
import { pdfMethods, warmUp } from './pdfMethods';
import type { PdfApi } from './protocol';

serveEngine<PdfApi>({
  load: (wasmUrl) => init({ module_or_path: wasmUrl }),
  methods: pdfMethods,
  warmUp,
});
