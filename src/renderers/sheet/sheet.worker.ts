/// <reference lib="webworker" />
import * as XLSX from 'xlsx';
import {
  DEFAULT_COL_WIDTH,
  DEFAULT_ROW_HEIGHT,
  MAX_COLS,
  MAX_ROWS,
  type SheetData,
  type SheetRequest,
  type SheetResponse,
} from './protocol';

declare const self: DedicatedWorkerGlobalScope;

const SAFE_URL = /^(https?:|mailto:)/i;
const NUMBER_TEXT = /^[-+]?(\d{1,3}(,\d{3})+|\d+)?(\.\d+)?%?$/;

let workbook: XLSX.WorkBook | null = null;
let isText = false;

function post(message: SheetResponse) {
  self.postMessage(message);
}

function convert(sheet: XLSX.WorkSheet): SheetData {
  const dense = (sheet['!data'] ?? []) as (XLSX.CellObject[] | undefined)[];
  const ref = sheet['!ref'];
  const range = ref ? XLSX.utils.decode_range(ref) : { s: { r: 0, c: 0 }, e: { r: -1, c: -1 } };
  const rowCount = Math.min(MAX_ROWS, range.e.r + 1, dense.length);
  let colCount = 0;
  for (let r = 0; r < rowCount; r++) colCount = Math.max(colCount, dense[r]?.length ?? 0);
  colCount = Math.min(MAX_COLS, colCount, range.e.c + 1);
  const truncated = range.e.r + 1 > MAX_ROWS || range.e.c + 1 > MAX_COLS;

  const cells: (string[] | null)[] = new Array(rowCount);
  const numeric: (number[] | null)[] = new Array(rowCount);
  const links: SheetData['links'] = [];
  for (let r = 0; r < rowCount; r++) {
    const row = dense[r];
    if (!row || row.length === 0) {
      cells[r] = null;
      numeric[r] = null;
      continue;
    }
    const texts = new Array<string>(colCount).fill('');
    let numbers: number[] | null = null;
    const end = Math.min(colCount, row.length);
    for (let c = 0; c < end; c++) {
      const cell = row[c];
      if (!cell) continue;
      let text: string;
      try {
        text = XLSX.utils.format_cell(cell);
      } catch {
        text = cell.v == null ? '' : String(cell.v);
      }
      texts[c] = text;
      if (cell.t === 'n' || cell.t === 'd' || (isText && NUMBER_TEXT.test(text) && text !== '')) {
        (numbers ??= []).push(c);
      }
      const target = cell.l?.Target;
      if (target && SAFE_URL.test(target)) links.push({ r, c, url: target });
    }
    cells[r] = texts;
    numeric[r] = numbers;
  }

  const colInfo = sheet['!cols'] ?? [];
  const colWidths = Array.from({ length: colCount }, (_, c) => {
    const info = colInfo[c];
    if (!info) return DEFAULT_COL_WIDTH;
    if (info.hidden) return 0;
    if (info.wpx) return Math.round(info.wpx * 1.1);
    if (info.wch) return Math.round(info.wch * 7.5 + 10);
    if (info.width) return Math.round(info.width * 7.5);
    return DEFAULT_COL_WIDTH;
  });
  const rowInfo = sheet['!rows'] ?? [];
  const rowHeights = Array.from({ length: rowCount }, (_, r) => {
    const info = rowInfo[r];
    if (!info) return DEFAULT_ROW_HEIGHT;
    if (info.hidden) return 0;
    const px = info.hpx ?? (info.hpt ? (info.hpt * 96) / 72 : undefined);
    return px ? Math.max(DEFAULT_ROW_HEIGHT, Math.round(px)) : DEFAULT_ROW_HEIGHT;
  });

  const merges = (sheet['!merges'] ?? [])
    .filter((m) => m.s.r < rowCount && m.s.c < colCount)
    .map((m) => ({ r0: m.s.r, c0: m.s.c, r1: Math.min(m.e.r, rowCount - 1), c1: Math.min(m.e.c, colCount - 1) }));

  return { rowCount, colCount, cells, numeric, colWidths, rowHeights, merges, links, truncated };
}

self.onmessage = (event: MessageEvent<SheetRequest>) => {
  const message = event.data;
  try {
    if (message.type === 'open') {
      isText = message.format === 'csv' || message.format === 'tsv';
      workbook = XLSX.read(new Uint8Array(message.data), {
        type: 'array',
        dense: true,
        raw: isText,
        FS: message.format === 'tsv' ? '\t' : undefined,
        cellHTML: false,
        cellFormula: false,
        sheetStubs: false,
      });
      const info = workbook.Workbook?.Sheets ?? [];
      post({
        type: 'opened',
        sheets: workbook.SheetNames.map((name, i) => ({ name, hidden: !!info[i]?.Hidden })),
      });
    } else if (message.type === 'sheet') {
      if (!workbook) throw new Error('No workbook is open.');
      const name = workbook.SheetNames[message.index];
      post({ type: 'sheet', index: message.index, data: convert(workbook.Sheets[name]) });
    }
  } catch (error) {
    post({ type: 'error', message: error instanceof Error ? error.message : String(error) });
  }
};
