/* tslint:disable */
/* eslint-disable */

/**
 * The bytes of an attachment.
 */
export function attachment(file: number, number: number, index: number): Uint8Array;

/**
 * Forget a file.
 */
export function close(file: number): void;

/**
 * How many messages the file has: one, except in an mbox file.
 */
export function count(file: number): number;

/**
 * A message: its description as JSON, its HTML and its text.
 */
export function message(file: number, number: number): Array<any>;

/**
 * Open a file and give its number, by which the other functions know it.
 */
export function open(data: Uint8Array): number;

/**
 * A panic ends the engine with no more than "unreachable" otherwise.
 */
export function report_panics(): void;

/**
 * A document in RTF as HTML.
 */
export function rich_text(data: Uint8Array): string;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly attachment: (a: number, b: number, c: number) => [number, number, number, number];
    readonly count: (a: number) => [number, number, number];
    readonly message: (a: number, b: number) => [number, number, number];
    readonly open: (a: number, b: number) => [number, number, number];
    readonly rich_text: (a: number, b: number) => [number, number, number, number];
    readonly close: (a: number) => void;
    readonly report_panics: () => void;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
