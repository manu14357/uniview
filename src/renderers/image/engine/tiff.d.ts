/* tslint:disable */
/* eslint-disable */

/**
 * Forget a file.
 */
export function close(file: number): void;

/**
 * Title, author and pages as JSON.
 */
export function describe(file: number): string;

/**
 * Draw a piece of a page: `[width, height, rgba, damaged]`.
 */
export function draw(file: number, page: number, x: number, y: number, width: number, height: number, shrink: number): Array<any>;

/**
 * Open a file and give its number, by which the other functions know it.
 */
export function open(data: Uint8Array): number;

/**
 * Open a file of so many bytes without having it in memory: `read` gets a
 * place and a size, and gives a `Uint8Array`.
 */
export function openOnDemand(size: number, read: Function): number;

/**
 * A panic ends the engine with no more than "unreachable" otherwise.
 */
export function report_panics(): void;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly describe: (a: number) => [number, number, number, number];
    readonly draw: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number, number];
    readonly open: (a: number, b: number) => [number, number, number];
    readonly openOnDemand: (a: number, b: any) => [number, number, number];
    readonly close: (a: number) => void;
    readonly report_panics: () => void;
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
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
