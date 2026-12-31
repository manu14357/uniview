/** A length as the status bar shows it. */
export function formatLength(value: number): string {
  return value.toLocaleString(undefined, { maximumFractionDigits: value >= 100 ? 1 : 2 });
}

/** A length that was measured: of 5/8 of an inch, 15.875 mm. The models have about seven digits. */
export function formatMeasured(value: number): string {
  return value.toLocaleString(undefined, { maximumFractionDigits: value >= 1000 ? 1 : value >= 100 ? 2 : 3 });
}
