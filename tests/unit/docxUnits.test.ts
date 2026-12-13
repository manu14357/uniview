import JSZip from 'jszip';
import { describe, expect, it } from 'vitest';
import { measuresToPoints, normalizeDocxUnits } from '../../src/renderers/docx/normalizeUnits';

describe('measuresToPoints', () => {
  it('converts unit-suffixed measures to points', () => {
    expect(measuresToPoints('<w:sz w:val="6mm"/>')).toBe('<w:sz w:val="17.01pt"/>');
    expect(measuresToPoints('<w:pgMar w:top="1in" w:left="2.54cm"/>')).toBe('<w:pgMar w:top="72pt" w:left="72pt"/>');
    expect(measuresToPoints('<w:ind w:left="1pc"/>')).toBe('<w:ind w:left="12pt"/>');
  });

  it('leaves plain numbers, points and identifiers alone', () => {
    const xml = '<w:sz w:val="24"/><w:spacing w:after="10pt"/><w:p w:rsidR="00A1B2C3"/>';
    expect(measuresToPoints(xml)).toBe(xml);
  });
});

describe('normalizeDocxUnits', () => {
  const build = async (body: string) => {
    const zip = new JSZip();
    zip.file('word/document.xml', `<w:document><w:body>${body}</w:body></w:document>`);
    return zip.generateAsync({ type: 'arraybuffer' });
  };

  it('returns the same buffer when nothing needs fixing', async () => {
    const data = await build('<w:sz w:val="24"/>');
    expect(await normalizeDocxUnits(data)).toBe(data);
  });

  it('rewrites the parts that use units', async () => {
    const fixed = await normalizeDocxUnits(await build('<w:sz w:val="3mm"/>'));
    const xml = await (await JSZip.loadAsync(fixed)).file('word/document.xml')!.async('string');
    expect(xml).toContain('w:val="8.5pt"');
  });
});
