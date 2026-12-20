// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { pageText } from '../../src/renderers/text/RichText';

describe('pageText', () => {
  it('writes a line for each paragraph, line break and list item', () => {
    expect(pageText('<p>One <b>two</b></p><p>three<br>four</p><ul><li>a</li><li>b</li></ul>')).toBe(
      'One two\nthree\nfour\na\nb',
    );
  });

  it('writes a table row by row, its cells apart', () => {
    const table = '<table><tr><td><p>Part</p></td><td><p>Qty</p></td></tr><tr><td>Shaft</td><td></td></tr></table><p>End</p>';
    expect(pageText(table)).toBe('Part\tQty\nShaft\t\nEnd');
  });

  it('gives the text as it reads, not as it is written', () => {
    expect(pageText('<p>a &lt;b&gt; &amp; &eacute;</p>')).toBe('a <b> & é');
    expect(pageText('')).toBe('');
  });
});
