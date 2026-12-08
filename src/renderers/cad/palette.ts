import type { CadPalette } from './CadView';

/** Viewer colours for a theme; layouts get a page on a tinted canvas. */
export function cadPalette(theme: 'light' | 'dark', sheet: boolean): CadPalette {
  if (theme === 'dark') {
    return sheet
      ? { background: '#0b0e14', paper: '#1a1f29', ink: '#e8eaee' }
      : { background: '#12161d', paper: '#12161d', ink: '#e8eaee' };
  }
  return sheet
    ? { background: '#e4e7ec', paper: '#ffffff', ink: '#14171c' }
    : { background: '#ffffff', paper: '#ffffff', ink: '#14171c' };
}

/** Colours used for exports: always ink on white. */
export const EXPORT_PALETTE: CadPalette = { background: '#ffffff', paper: '#ffffff', ink: '#000000' };
