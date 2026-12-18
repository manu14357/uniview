/** A length as the status bar shows it. */
export function formatLength(value: number): string {
  return value.toLocaleString(undefined, { maximumFractionDigits: value >= 100 ? 1 : 2 });
}
