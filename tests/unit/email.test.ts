import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { parseEml, replaceContentIds } from '../../src/renderers/email/parseEmail';

const sample = join(import.meta.dirname, '..', '..', 'demo', 'public', 'samples', 'site-report.eml');

describe('parseEml', () => {
  it('reads headers, bodies and attachments', async () => {
    const bytes = readFileSync(sample);
    const email = await parseEml(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength));
    expect(email.subject).toBe('Weekly site report');
    expect(email.from).toBe('Field Team <field.team@example.com>');
    expect(email.to).toEqual(['Project Office <office@example.com>']);
    expect(email.cc).toEqual(['Engineering <engineering@example.com>']);
    expect(email.date?.toISOString()).toBe('2026-12-11T16:30:00.000Z');
    expect(email.html).toContain('cid:chart@uniview');
    expect(email.text).toContain('Installation at Building A');
    const names = email.attachments.map((a) => a.name);
    expect(names).toEqual(expect.arrayContaining(['chart.png', 'orders.csv']));
    const chart = email.attachments.find((a) => a.name === 'chart.png')!;
    expect(chart.contentId).toBe('chart@uniview');
    expect(chart.data[1]).toBe(0x50); // "P" of the PNG signature
  });
});

describe('replaceContentIds', () => {
  it('swaps cid: references for known inline parts only', () => {
    const urls = new Map([['logo@x', 'data:image/png;base64,AA']]);
    expect(replaceContentIds('<img src="cid:logo@x"><img src="cid:other">', urls)).toBe(
      '<img src="data:image/png;base64,AA"><img src="cid:other">',
    );
  });
});

describe('iconv-lite stand-in', () => {
  it('decodes code-page strings with TextDecoder', async () => {
    const { decode } = await import('../../src/renderers/email/iconv-lite');
    expect(decode(new Uint8Array([0x63, 0x61, 0x66, 0xe9]), 'windows-1252')).toBe('café');
    expect(decode(new Uint8Array([0x41]), 'not-an-encoding')).toBe('A');
  });
});
