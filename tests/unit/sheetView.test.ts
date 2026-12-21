import { describe, expect, it } from 'vitest';
import { Axis } from '../../src/renderers/sheet/axis';
import { Merges } from '../../src/renderers/sheet/merges';
import { contrast, mix, onDark, parseHex } from '../../src/renderers/sheet/paint/palette';
import { drawingBox, isCollapsed } from '../../src/renderers/sheet/paint/drawings';
import { paintSparkline } from '../../src/renderers/sheet/paint/sparkline';
import { squeezed } from '../../src/renderers/sheet/paint/text';
import { columnName, MAX_COLS, MAX_ROWS, type Sparkline } from '../../src/renderers/sheet/protocol';
import { LONGEST, Scroller } from '../../src/renderers/sheet/scroller';
import {
  addressOf,
  extendTo,
  moveSelection,
  selectCell,
  selectColumns,
  selectRange,
  selectRows,
  type Ground,
} from '../../src/renderers/sheet/selection';

describe('sparklines', () => {
  /** What is painted, with whole numbers for places. */
  function painted(spark: Sparkline, box: [number, number, number, number], scale = 1) {
    const calls: string[] = [];
    const values: Record<string, unknown> = {};
    const context = new Proxy(values, {
      get: (_, name: string) => (...args: number[]) => {
        if (/fillRect|To$|^arc$/.test(name)) calls.push(`${name} ${args.slice(0, 4).map(Math.round).join(' ')} ${name === 'fillRect' ? values.fillStyle : ''}`.trim());
      },
      set: (target, name: string, value) => ((target[name] = value), true),
    }) as unknown as CanvasRenderingContext2D;
    paintSparkline(context, spark, box, scale, (color) => color ?? 'text');
    return calls;
  }

  it('stand on their axis as columns', () => {
    const spark: Sparkline = { line: false, color: 'blue', zero: 0.25, points: [0, null, 1, 0.25], axis: null, marks: [[2, 'red']] };
    expect(painted(spark, [0, 0, 45, 25])).toEqual(['fillRect 2 17 8 5 blue', 'fillRect 22 2 8 15 red', 'fillRect 32 16 8 1 blue', 'fillRect 2 17 40 1 text']);
    expect(painted({ ...spark, axis: undefined }, [0, 0, 90, 50], 2)[0]).toBe('fillRect 4 35 16 10 blue');
    expect(painted(spark, [0, 0, 4, 25])).toEqual([]);
    expect(painted({ line: false, color: null, zero: 1, points: [1] }, [0, 0, 45, 25])).toEqual(['fillRect 2 2 32 1 text']);
  });

  it('leave a gap in a line where there is no number', () => {
    const spark: Sparkline = { line: true, color: 'blue', weight: 0.75, zero: 0, points: [0, 1, null, 0.5, null] };
    const calls = painted(spark, [0, 0, 47, 27]);
    expect(calls).toEqual(['moveTo 3 23', 'lineTo 13 3', 'moveTo 33 13', 'arc 33 13 1 0']);
    expect(painted({ ...spark, marks: [[0, 'red']] }, [0, 0, 47, 27]).filter((call) => call.startsWith('arc'))).toHaveLength(2);
  });
});

describe('column names', () => {
  it('count like a spreadsheet', () => {
    expect([0, 25, 26, 27, 51, 52, 701, 702, MAX_COLS - 1].map(columnName)).toEqual(['A', 'Z', 'AA', 'AB', 'AZ', 'BA', 'ZZ', 'AAA', 'XFD']);
  });
});

describe('positions of rows and columns', () => {
  // 10 px each; rows 2 and 3 are hidden, row 5 has 30 px.
  const axis = new Axis([0, 10, 2, 0, 4, 10, 5, 30, 6, 10], 100, 1);

  it('finds what is at a position and where it starts', () => {
    expect([0, 1, 2, 4, 5, 6, 7].map((i) => axis.start(i))).toEqual([0, 10, 20, 20, 30, 60, 70]);
    expect([0, 9, 10, 19, 20, 29, 30, 59, 60].map((p) => axis.at(p))).toEqual([0, 0, 1, 1, 4, 4, 5, 5, 6]);
    expect(axis.total).toBe(axis.start(100));
  });

  it('stays inside of the sheet', () => {
    expect(axis.at(-5)).toBe(0);
    expect(axis.at(1e9)).toBe(99);
  });

  it('steps over what is hidden', () => {
    expect([axis.next(2, 1), axis.next(3, -1), axis.next(-1, -1), axis.next(100, 1)]).toEqual([4, 1, null, null]);
    expect(new Axis([0, 10, 3, 0], 100, 1).next(3, 1)).toBeNull();
    expect(new Axis([0, 0], 100, 1).at(0)).toBe(0);
  });

  it('keeps sizes whole, and never loses a row at a small zoom', () => {
    const small = new Axis([0, 20, 1, 1], 10, 0.33);
    expect([small.size(0), small.size(1)]).toEqual([7, 1]);
  });

  it('needs no memory for a million equal rows', () => {
    const rows = new Axis([0, 20], MAX_ROWS, 4);
    expect(rows.start(MAX_ROWS)).toBe(MAX_ROWS * 80);
    expect(rows.at(MAX_ROWS * 80 - 1)).toBe(MAX_ROWS - 1);
  });
});

describe('drawings over hidden cells', () => {
  // Rows 2 and 3 are hidden, as is column 1.
  const axes = { rows: new Axis([0, 10, 2, 0, 4, 10], 100, 1), cols: new Axis([0, 20, 1, 0, 2, 20], 100, 1) };
  const collapsed = (from: [number, number, number], to: [number, number, number]) => {
    const corner = ([col, row, y]: [number, number, number]): [number, number, number, number, number, number] => [col, 0, 0, row, y, 0];
    const drawing = { anchor: { from: corner(from), to: corner(to) } };
    return isCollapsed(drawing, axes, drawingBox(drawing, axes, 1));
  };

  it('are hidden with all of their rows or columns, but level lines are not', () => {
    expect(collapsed([0, 2, 0], [3, 3, 5])).toBe(true);
    expect(collapsed([1, 0, 0], [2, 5, 0])).toBe(true);
    expect(collapsed([0, 1, 0], [3, 4, 0])).toBe(false);
    expect(collapsed([0, 5, 3], [3, 5, 3])).toBe(false);
  });
});

describe('texts that are a little too wide', () => {
  it('are set narrower, but much too wide ones are cut off', () => {
    expect(squeezed(50, 60)).toBe(1);
    expect(squeezed(100, 95)).toBeCloseTo(0.95);
    expect(squeezed(100, 60)).toBe(1);
    expect(squeezed(100, Infinity)).toBe(1);
  });
});

describe('scrolling', () => {
  it('follows the browser on sheets that are not too long', () => {
    const scroller = new Scroller();
    scroller.resize(10_000, 500);
    scroller.scrolled(1234);
    expect(scroller.position).toBe(1234);
    expect(scroller.moveTo(99_999)).toBe(9500);
  });

  it('reaches the last row of the longest sheet', () => {
    const scroller = new Scroller();
    const content = MAX_ROWS * 80;
    scroller.resize(content, 800);
    expect(scroller.length).toBe(LONGEST);
    scroller.scrolled(LONGEST - 800);
    expect(scroller.position).toBe(content - 800);
    scroller.scrolled(0);
    expect(scroller.position).toBe(0);
  });

  it('moves a long sheet by as much as the wheel does', () => {
    const scroller = new Scroller();
    scroller.resize(MAX_ROWS * 80, 800);
    const native = scroller.moveTo(40_000_000);
    scroller.scrolled(native + 100);
    expect(scroller.position).toBe(40_000_100);
    // Dragging the bar is a large step, and goes to that part of the sheet.
    scroller.scrolled((LONGEST - 800) / 4);
    expect(scroller.position / scroller.most).toBeCloseTo(0.25);
  });
});

describe('merged areas', () => {
  const merges = new Merges(new Uint32Array([1, 1, 2, 3, 5, 5, 9, 5]));

  it('are found by each of their cells', () => {
    expect(merges.at(2, 2)).toEqual({ r0: 1, c0: 1, r1: 2, c1: 3 });
    expect(merges.at(3, 2)).toBeNull();
    expect(merges.within({ r0: 2, c0: 0, r1: 6, c1: 9 }).size).toBe(5);
  });

  it('are never cut by a selection', () => {
    expect(merges.whole({ r0: 2, c0: 3, r1: 6, c1: 5 })).toEqual({ r0: 1, c0: 1, r1: 9, c1: 5 });
  });
});

describe('selection', () => {
  const axes = { rows: new Axis([0, 20, 3, 0, 4, 20], MAX_ROWS, 1), cols: new Axis([0, 64], MAX_COLS, 1) };
  const texts = new Set(['0:0', '1:0', '2:0', '7:0', '8:0']);
  const ground: Ground = {
    axes,
    merges: new Merges(new Uint32Array([1, 2, 1, 4])),
    rows: 20,
    cols: 6,
    pageRows: 10,
    hasText: (row, col) => texts.has(`${row}:${col}`),
  };
  const press = (row: number, col: number, key: string, more: { shiftKey?: boolean; isFar?: boolean } = {}) => {
    const next = moveSelection({ key, shiftKey: false, isFar: false, ...more }, selectCell(ground.merges, row, col), ground);
    return next && addressOf(next);
  };

  it('moves with the keys', () => {
    expect(press(0, 0, 'ArrowRight')).toBe('B1');
    expect(press(0, 0, 'ArrowLeft')).toBe('A1');
    expect(press(2, 0, 'ArrowDown')).toBe('A5'); // row 4 is hidden
    expect(press(1, 1, 'Tab')).toBe('C2:E2'.slice(0, 2)); // a merged cell is named by its first
    expect(press(1, 3, 'ArrowRight')).toBe('F2');
    expect(press(5, 3, 'Home')).toBe('A6');
    expect(press(5, 3, 'End', { isFar: true })).toBe('F20');
    expect(press(5, 3, 'PageDown')).toBe('D16');
    expect(press(5, 3, 'PageUp')).toBe('D1');
    expect(press(5, 3, 'x')).toBeNull();
  });

  it('jumps to the edge of the data', () => {
    expect(press(0, 0, 'ArrowDown', { isFar: true })).toBe('A3');
    expect(press(2, 0, 'ArrowDown', { isFar: true })).toBe('A8');
    expect(press(8, 0, 'ArrowDown', { isFar: true })).toBe('A20');
    expect(press(7, 0, 'ArrowUp', { isFar: true })).toBe('A3');
  });

  it('grows with Shift, from the active cell', () => {
    const first = selectCell(ground.merges, 5, 1);
    const down = moveSelection({ key: 'ArrowDown', shiftKey: true, isFar: false }, first, ground)!;
    const left = moveSelection({ key: 'ArrowLeft', shiftKey: true, isFar: false }, down, ground)!;
    expect(addressOf(left)).toBe('A6:B7');
    expect(addressOf(extendTo(left, ground.merges, 0, 0))).toBe('A1:B6');
    expect(addressOf(moveSelection({ key: 'a', shiftKey: false, isFar: true }, left, ground)!)).toBe('A1:F20');
  });

  it('starts at the first cell when nothing is selected', () => {
    expect(addressOf(moveSelection({ key: 'ArrowDown', shiftKey: false, isFar: false }, null, ground)!)).toBe('A1');
    expect(moveSelection({ key: 'b', shiftKey: false, isFar: false }, null, ground)).toBeNull();
  });

  it('names rows, columns and ranges', () => {
    expect(addressOf(selectRows(4, 2))).toBe('3:5');
    expect(addressOf(selectColumns(1, 3))).toBe('B:D');
    expect(addressOf(selectRange(ground.merges, { r0: 0, c0: 0, r1: 3, c1: 2 }))).toBe('A1:E4');
  });

  it('knows whole columns of a text file, which has more rows than a spreadsheet', () => {
    const count = 100_000_000;
    expect(addressOf(selectColumns(1, 3, count), count)).toBe('B:D');
    expect(addressOf(selectRange(ground.merges, { r0: 0, c0: 0, r1: MAX_ROWS - 1, c1: 0 }), count)).toBe(`A1:A${MAX_ROWS}`);
  });
});

describe('colours on a dark surface', () => {
  it('lightens what could not be read', () => {
    expect(contrast(parseHex(onDark('#000080', '#16181d'))!, parseHex('#16181d')!)).toBeGreaterThan(4.5);
    expect(onDark('#ffff00', '#16181d')).toBe('#ffff00');
  });

  it('leaves white text on white paper hidden', () => {
    expect(onDark('#ffffff', '#16181d')).toBe('#16181d');
  });

  it('mixes', () => {
    expect(mix('#000000', '#ffffff', 0.5)).toBe('#808080');
    expect(mix('red', '#ffffff', 0.5)).toBe('red');
  });
});
