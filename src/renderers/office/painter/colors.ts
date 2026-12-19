const known = new Map<number, string>();

/** CSS for a colour of a display list, `0xRRGGBBAA`. */
export function rgba(color: number): string {
  let css = known.get(color);
  if (css === undefined) {
    css = `#${color.toString(16).padStart(8, '0')}`;
    if (known.size > 4096) known.clear();
    known.set(color, css);
  }
  return css;
}
