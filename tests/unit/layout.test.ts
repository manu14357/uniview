import { describe, expect, it } from 'vitest';
import { fitScale } from '../../src/renderers/cad/CadView';
import { parseColor } from '../../src/utils/webgl';
import { drawScale, pageAt, pageOffsets, rotatedSize } from '../../src/renderers/pages/layout';
import { columnName, indexAt, prefixSums } from '../../src/renderers/sheet/protocol';

describe('page layout helpers', () => {
  it('stacks pages with a gap and padding', () => {
    const { tops, total } = pageOffsets([100, 200, 50], 10, 20);
    expect(tops).toEqual([20, 130, 340]);
    expect(total).toBe(20 + 100 + 10 + 200 + 10 + 50 + 20);
  });

  it('finds the page at a scroll position', () => {
    const tops = [20, 130, 340];
    expect(pageAt(tops, 0)).toBe(0);
    expect(pageAt(tops, 129)).toBe(0);
    expect(pageAt(tops, 130)).toBe(1);
    expect(pageAt(tops, 10_000)).toBe(2);
  });

  it('swaps width and height for quarter turns', () => {
    expect(rotatedSize({ width: 3, height: 4 }, 90)).toEqual({ width: 4, height: 3 });
    expect(rotatedSize({ width: 3, height: 4 }, 180)).toEqual({ width: 3, height: 4 });
  });

  it('draws a page whole until that takes too many pixels', () => {
    expect(drawScale({ width: 1000, height: 1000 }, 1, 2)).toEqual({ scale: 2, partial: false });
    const large = drawScale({ width: 8000, height: 8000 }, 1, 2);
    expect(large.partial).toBe(true);
    expect(large.scale).toBeLessThan(1);
  });
});

describe('spreadsheet helpers', () => {
  it('names columns like a spreadsheet', () => {
    expect([0, 25, 26, 27, 51, 52, 701, 702].map(columnName)).toEqual(['A', 'Z', 'AA', 'AB', 'AZ', 'BA', 'ZZ', 'AAA']);
  });

  it('maps positions to rows and columns', () => {
    const offsets = prefixSums([10, 0, 30]);
    expect(Array.from(offsets)).toEqual([0, 10, 10, 40]);
    expect(indexAt(offsets, 5)).toBe(0);
    expect(indexAt(offsets, 10)).toBe(2);
    expect(indexAt(offsets, 999)).toBe(2);
  });
});

describe('CAD view helpers', () => {
  it('parses colours', () => {
    expect(parseColor('#fff')).toEqual([1, 1, 1]);
    expect(parseColor('#ff0000')).toEqual([1, 0, 0]);
    expect(parseColor('rgb(0, 51, 255)')).toEqual([0, 0.2, 1]);
  });

  it('fits bounds into a viewport with a margin', () => {
    expect(fitScale([0, 0, 100, 50], 1000, 1000, 0)).toBe(10);
    expect(fitScale([0, 0, 100, 50], 1000, 1000, 0.1)).toBe(8);
  });
});
