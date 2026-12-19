/** Colours of the grid itself; those of the cells come from the file. */
export interface Palette {
  surface: string;
  header: string;
  headerText: string;
  line: string;
  strongLine: string;
  text: string;
  accent: string;
  accentSoft: string;
  /** Family of the column and row names. */
  font: string;
  dark: boolean;
}

type Rgb = [number, number, number];

export function parseHex(color: string): Rgb | null {
  const match = /^#([0-9a-f]{6})$/i.exec(color.trim());
  if (!match) return null;
  const n = parseInt(match[1], 16);
  return [n >> 16, (n >> 8) & 255, n & 255];
}

const toHex = (rgb: Rgb) => `#${rgb.map((c) => Math.round(c).toString(16).padStart(2, '0')).join('')}`;

function luminance([r, g, b]: Rgb): number {
  const linear = (c: number) => (c / 255 <= 0.04045 ? c / 255 / 12.92 : ((c / 255 + 0.055) / 1.055) ** 2.4);
  return 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
}

export function contrast(a: Rgb, b: Rgb): number {
  const [x, y] = [luminance(a), luminance(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

const adapted = new Map<string, string>();

/**
 * A colour of text or lines that was chosen for white paper, on the dark
 * surface: lighter if it could not be seen. What is white on white in the
 * file, which people use to hide things, stays hidden.
 */
export function onDark(color: string, surface: string): string {
  const key = color + surface;
  const known = adapted.get(key);
  if (known) return known;
  const [rgb, behind] = [parseHex(color), parseHex(surface)];
  let result = color;
  if (rgb && behind) {
    if (contrast(rgb, [255, 255, 255]) < 1.1) result = surface;
    else {
      let light = rgb;
      for (let t = 0.1; contrast(light, behind) < 4.5 && t <= 1; t += 0.1) {
        light = rgb.map((c) => c + (255 - c) * t) as Rgb;
      }
      result = toHex(light);
    }
  }
  if (adapted.size > 5000) adapted.clear();
  adapted.set(key, result);
  return result;
}

/** A mix of two colours, `t` of the way from `a` to `b`. */
export function mix(a: string, b: string, t: number): string {
  const [x, y] = [parseHex(a), parseHex(b)];
  if (!x || !y) return a;
  return toHex(x.map((c, i) => c + (y[i] - c) * t) as Rgb);
}

/** Read the colours of the viewer's theme from its stylesheet. */
export function readPalette(element: Element): Palette {
  const style = getComputedStyle(element);
  const get = (name: string, usual: string) => style.getPropertyValue(`--uv-${name}`).trim() || usual;
  const surface = get('surface', '#ffffff');
  const rgb = parseHex(surface);
  return {
    surface,
    header: get('surface-2', '#f5f6f8'),
    headerText: get('muted', '#667085'),
    line: get('border', '#e2e5ea'),
    strongLine: get('border-strong', '#cdd2da'),
    text: get('text', '#161a21'),
    accent: get('accent', '#2563eb'),
    accentSoft: get('accent-soft', 'rgb(37 99 235 / 0.12)'),
    font: style.fontFamily || 'sans-serif',
    dark: rgb ? luminance(rgb) < 0.2 : false,
  };
}
