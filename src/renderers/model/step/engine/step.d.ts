/* tslint:disable */
/* eslint-disable */

/**
 * A file that was read, but not drawn yet.
 */
export class Opened {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Draws what was not given away.
     */
    finish(): PackedModel;
    /**
     * Gives shares of the work away to at most so many other workers, as bytes
     * for `openShare`. A small file has none to give.
     */
    shareOut(helpers: number): Uint8Array[];
}

/**
 * A model ready for the viewer. Each buffer can be taken once.
 */
export class PackedModel {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Parts, mesh ranges, bounds and notes as JSON; see `protocol.ts`.
     */
    info(): string;
    /**
     * Of each block its vertices, indices and edge lines, one after the other.
     */
    takeBlocks(): Array<any>;
    /**
     * Per placed mesh: mesh, node, and the node's colour as RGBA bytes.
     */
    takeLinks(): Uint32Array;
    /**
     * Per placed mesh its 3x4 matrix, row by row.
     */
    takeMatrices(): Float32Array;
}

/**
 * The pieces of a file that is too large to be in the memory as a whole.
 */
export class Pieces {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Takes what [`digest_piece`] made of the piece with this number.
     */
    add(number: number, digest: Uint8Array): void;
    /**
     * Takes the next piece as it is in the file.
     */
    addNext(piece: Uint8Array): void;
    /**
     * The first half of `open` for them, which uses them up.
     */
    begin(): Opened;
    constructor();
}

/**
 * The first half of `open`.
 */
export function begin(bytes: Uint8Array): Opened;

export function digest(piece: Uint8Array, is_first: boolean): Uint8Array;

/**
 * From now on `callback` gets what there is of a scene now and then, each time
 * only what is new. Without one, scenes are only shown whole.
 */
export function onLook(callback?: Function | null): void;

export function open(bytes: Uint8Array): PackedModel;

/**
 * Draws one share of a file.
 */
export function openShare(bytes: Uint8Array): PackedModel;

/**
 * A panic ends the engine with no more than "unreachable" otherwise.
 */
export function report_panics(): void;

/**
 * Opens a small file with every kind of surface, so that the engine's code is
 * compiled before the first real file comes.
 */
export function warmUp(): void;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_opened_free: (a: number, b: number) => void;
    readonly __wbg_pieces_free: (a: number, b: number) => void;
    readonly begin: (a: number, b: number) => [number, number, number];
    readonly digest: (a: number, b: number, c: number) => [number, number, number, number];
    readonly open: (a: number, b: number) => [number, number, number];
    readonly openShare: (a: number, b: number) => [number, number, number];
    readonly opened_finish: (a: number) => number;
    readonly opened_shareOut: (a: number, b: number) => [number, number];
    readonly pieces_add: (a: number, b: number, c: number, d: number) => void;
    readonly pieces_addNext: (a: number, b: number, c: number) => void;
    readonly pieces_begin: (a: number) => [number, number, number];
    readonly pieces_new: () => number;
    readonly warmUp: () => void;
    readonly __wbg_packedmodel_free: (a: number, b: number) => void;
    readonly onLook: (a: number) => void;
    readonly packedmodel_info: (a: number) => [number, number];
    readonly packedmodel_takeBlocks: (a: number) => any;
    readonly packedmodel_takeLinks: (a: number) => any;
    readonly packedmodel_takeMatrices: (a: number) => any;
    readonly report_panics: () => void;
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __externref_drop_slice: (a: number, b: number) => void;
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
