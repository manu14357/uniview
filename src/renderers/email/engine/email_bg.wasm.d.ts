/* tslint:disable */
/* eslint-disable */
export const memory: WebAssembly.Memory;
export const attachment: (a: number, b: number, c: number) => [number, number, number, number];
export const count: (a: number) => [number, number, number];
export const message: (a: number, b: number) => [number, number, number];
export const open: (a: number, b: number) => [number, number, number];
export const rich_text: (a: number, b: number) => [number, number, number, number];
export const close: (a: number) => void;
export const report_panics: () => void;
export const __wbindgen_malloc: (a: number, b: number) => number;
export const __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
export const __wbindgen_exn_store: (a: number) => void;
export const __externref_table_alloc: () => number;
export const __wbindgen_externrefs: WebAssembly.Table;
export const __externref_table_dealloc: (a: number) => void;
export const __wbindgen_free: (a: number, b: number, c: number) => void;
export const __wbindgen_start: () => void;
