export const ENGINES: Record<string, { crate: string; out: string }>;
export function cargoEnv(flags?: string[]): NodeJS.ProcessEnv;
export function sourcesOf(name: string): string;
export function builtFrom(name: string): string;
export function noteSources(name: string, sources: string): void;
