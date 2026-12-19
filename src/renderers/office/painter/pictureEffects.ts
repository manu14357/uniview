/** Changes to the colours of a picture; see the table in `list.rs`. */
export type PictureEffect =
  | { kind: 'gray' }
  | { kind: 'black-white'; at: number }
  | { kind: 'brightness'; brightness: number; contrast: number }
  | { kind: 'duotone'; dark: number; bright: number }
  | { kind: 'replace'; from: number; to: number }
  | { kind: 'invert' };

const NONE: PictureEffect[] = [];

export function readPictureEffects(
  words: Uint32Array,
  floats: Float32Array,
  at: number,
): PictureEffect[] {
  if (words[at] === 0) return NONE;
  const effects: PictureEffect[] = [];
  for (let i = 0, effect = at + 1; i < words[at]; i++, effect += 3) {
    const [kind, a, b] = words.subarray(effect, effect + 3);
    if (kind === 0) effects.push({ kind: 'gray' });
    else if (kind === 1) effects.push({ kind: 'black-white', at: floats[effect + 1] });
    else if (kind === 2) {
      effects.push({
        kind: 'brightness',
        brightness: floats[effect + 1],
        contrast: floats[effect + 2],
      });
    } else if (kind === 3) effects.push({ kind: 'duotone', dark: a, bright: b });
    else if (kind === 4) effects.push({ kind: 'replace', from: a, to: b });
    else if (kind === 5) effects.push({ kind: 'invert' });
  }
  return effects;
}

/** How far apart two colours may be that a file means to be the same. */
const SAME = 12;

/** Change pixels (red, green, blue, opacity) in place. */
export function applyEffects(pixels: Uint8ClampedArray, effects: readonly PictureEffect[]): void {
  for (const effect of effects) {
    if (effect.kind === 'gray' || effect.kind === 'black-white' || effect.kind === 'duotone') {
      const split = effect.kind === 'black-white' ? effect.at * 255 : -1;
      const [dark, bright] =
        effect.kind === 'duotone' ? [effect.dark, effect.bright] : [0, 0xffffff00];
      // One entry per brightness, so that a pixel only looks it up.
      const tables = [24, 16, 8].map((shift) =>
        Uint8ClampedArray.from({ length: 256 }, (_, level) => {
          const value = split >= 0 ? (level >= split ? 255 : 0) : level;
          const [from, to] = [(dark >>> shift) & 255, (bright >>> shift) & 255];
          return from + ((to - from) * value) / 255;
        }),
      );
      for (let i = 0; i < pixels.length; i += 4) {
        const level = (pixels[i] * 77 + pixels[i + 1] * 150 + pixels[i + 2] * 29) >> 8;
        pixels[i] = tables[0][level];
        pixels[i + 1] = tables[1][level];
        pixels[i + 2] = tables[2][level];
      }
    } else if (effect.kind === 'replace') {
      const [r, g, b] = [24, 16, 8].map((shift) => (effect.from >>> shift) & 255);
      const to = [24, 16, 8, 0].map((shift) => (effect.to >>> shift) & 255);
      for (let i = 0; i < pixels.length; i += 4) {
        const away = Math.max(
          Math.abs(pixels[i] - r),
          Math.abs(pixels[i + 1] - g),
          Math.abs(pixels[i + 2] - b),
        );
        if (away <= SAME && pixels[i + 3] > 0) pixels.set(to, i);
      }
    } else {
      const invert = effect.kind === 'invert';
      const brightness = invert ? 0 : effect.brightness;
      const contrast = invert ? 0 : effect.contrast;
      // Full contrast leaves black and white only, none leaves gray.
      const slope = contrast >= 0 ? 1 / Math.max(1 - contrast, 0.004) : 1 + contrast;
      const table = Uint8ClampedArray.from({ length: 256 }, (_, level) =>
        invert ? 255 - level : (level - 127.5) * slope + 127.5 + brightness * 255,
      );
      for (let i = 0; i < pixels.length; i += 4) {
        pixels[i] = table[pixels[i]];
        pixels[i + 1] = table[pixels[i + 1]];
        pixels[i + 2] = table[pixels[i + 2]];
      }
    }
  }
}
