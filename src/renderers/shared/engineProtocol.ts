/** Messages between a page and an engine worker; see engineHost.ts and engineServe.ts. */

/** The methods an engine worker answers. */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type EngineApi = { [method: string]: (...args: any[]) => any };

export type EngineRequest =
  /** Load the engine, and let it warm up while there is nothing else to do. */
  | { type: 'prepare'; wasmUrl: string }
  /** Higher priorities are served first; equal ones in the order they came. */
  | { type: 'call'; id: number; method: string; args: unknown[]; priority: number; wasmUrl: string }
  /** Drop a call that has not started. */
  | { type: 'cancel'; id: number };

export type EngineResponse =
  /** The engine is loaded and works on this call now; nothing else is heard until it is done. */
  | { type: 'started'; id: number }
  | { type: 'result'; id: number; value: unknown }
  /** `fatal`: the engine is broken (a panic, or out of memory) and needs a new worker. */
  | { type: 'error'; id: number; message: string; code?: string; fatal: boolean };
