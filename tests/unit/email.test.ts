import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { beforeAll, describe, expect, it } from 'vitest';
import { detectFormat } from '../../src/core/formats';
import { formatDay, formatSize } from '../../src/renderers/email/formatDate';
import { emailReader } from '../../src/renderers/email/emailReader';
import { initSync } from '../../src/renderers/email/engine/email.js';
import { readPlainText } from '../../src/renderers/email/plainText';
import { hasRemoteContent, wrapUntrustedHtml } from '../../src/renderers/text/SafeFrame';

const root = join(import.meta.dirname, '..', '..');
const bytes = (data: Uint8Array): ArrayBuffer => new Uint8Array(data).buffer;
const text = (value: string) => bytes(new TextEncoder().encode(value));

beforeAll(() => {
  initSync({ module: readFileSync(join(root, 'src', 'renderers', 'email', 'engine', 'email_bg.wasm')) });
});

describe('email engine', () => {
  it('reads headers, bodies, inline pictures and attachments', () => {
    const data = readFileSync(join(root, 'demo', 'public', 'samples', 'site-report.eml'));
    const { count, message } = emailReader.open(1, bytes(data));
    expect(count).toBe(1);
    expect(message.subject).toBe('Weekly site report');
    expect(message.from).toEqual([{ name: 'Field Team', address: 'field.team@example.com' }]);
    expect(message.to).toEqual([{ name: 'Project Office', address: 'office@example.com' }]);
    expect(message.cc).toEqual([{ name: 'Engineering', address: 'engineering@example.com' }]);
    expect(new Date(message.date!).toISOString()).toBe('2026-12-11T16:30:00.000Z');
    expect(message.html).toContain('src="data:image/png;base64,iVBOR');
    expect(message.html).not.toContain('cid:');
    expect(message.attachments.map(({ name, shown }) => [name, shown])).toEqual([
      ['chart.png', true],
      ['orders.csv', false],
    ]);
    const chart = emailReader.attachment(1, 0, 0);
    expect(chart[1]).toBe(0x50); // "P" of the PNG signature
    expect(chart.length).toBe(message.attachments[0].size);
    emailReader.close(1);
  });

  it('decodes old code pages', () => {
    const data = new Uint8Array([
      ...new TextEncoder().encode('Subject: =?shift_jis?B?k/qWe4zq?=\nContent-Type: text/plain; charset=windows-1251\n\n'),
      0xcf,
      0xf0,
      0xe8,
    ]);
    const { message } = emailReader.open(1, bytes(data));
    expect(message.subject).toBe('日本語');
    expect(message.text?.trim()).toBe('При');
    emailReader.close(1);
  });

  it('goes through the messages of a mailbox', () => {
    const mailbox = 'From a Fri Dec 11 16:30:00 2026\nSubject: one\n\n1\n\nFrom b Fri Dec 11 16:31:00 2026\nSubject: two\n\n2\n';
    const { count, message } = emailReader.open(1, text(mailbox));
    expect([count, message.subject]).toEqual([2, 'one']);
    expect(emailReader.message(1, 1).subject).toBe('two');

    emailReader.close(1);
  });

  it('refuses what is no email, in words for a person', () => {
    expect(() => emailReader.open(1, new ArrayBuffer(0))).toThrow(/^\[empty\] /);
    expect(() => emailReader.open(1, bytes(readFileSync(join(root, 'demo/public/samples/pattern.png'))))).toThrow(
      /^\[(damaged|unsupported)\] [A-Z].*\.$/,
    );
  });

  it('says when a file was closed, and closes twice without harm', () => {
    emailReader.open(1, text('Subject: a\n\nb'));
    emailReader.close(1);
    emailReader.close(1);
    expect(() => emailReader.message(1, 0)).toThrow('closed');
  });
});

describe('a hostile message', () => {
  it('stays in the frame without scripts, and its pictures wait for the reader', () => {
    const { message } = emailReader.open(
      1,
      text(
        'Content-Type: text/html\n\n<script>parent.x=1</script><img src="https://example.com/p.gif"><a href="javascript:x()">a</a>',
      ),
    );
    emailReader.close(1);
    expect(hasRemoteContent(message.html!)).toBe(true);
    const shown = wrapUntrustedHtml(message.html!, false);
    expect(shown).toContain("default-src 'none'");
    expect(shown).not.toContain('<script');

  });
});

describe('readPlainText', () => {
  const links = (value: string) => readPlainText(value).flatMap((p) => (p.kind === 'link' ? [p.href] : []));

  it('finds web and mail addresses without the punctuation behind them', () => {
    expect(links('See https://example.com/a_(b), www.example.org. Or (https://example.com/c)!')).toEqual([
      'https://example.com/a_(b)',
      'https://www.example.org',
      'https://example.com/c',
    ]);
    expect(links('write to first.last+tag@mail.example.com.')).toEqual(['mailto:first.last+tag@mail.example.com']);
    expect(links('javascript:alert(1) file:///c:/x a@b')).toEqual([]);
  });

  it('keeps every letter', () => {
    const value = 'Hi,\r\n\n> quoted www.example.com\n>> older\nanswer\n\n> end';
    const flat = (pieces: ReturnType<typeof readPlainText>): string =>
      pieces.map((p) => (p.kind === 'quote' ? flat(p.pieces) : p.text)).join('');
    const pieces = readPlainText(value);
    expect(flat(pieces)).toBe(value);
    expect(pieces.filter((p) => p.kind === 'quote')).toHaveLength(2);
    expect(readPlainText('')).toEqual([]);
  });

  it('does not slow down on long lines and large texts', () => {
    const started = performance.now();
    for (const value of ['a'.repeat(390_000), 'a.'.repeat(190_000), '>'.repeat(390_000), '@-'.repeat(190_000), `http://${'.'.repeat(380_000)}a`, 'x'.repeat(5e6)]) {
      readPlainText(value);
    }
    expect(performance.now() - started).toBeLessThan(2000);
  });
});

describe('format detection', () => {
  it('knows the mail files by name, and winmail.dat by content', () => {
    const empty = new ArrayBuffer(0);
    for (const name of ['a.eml', 'a.mbox', 'a.emlx', 'a.mht']) expect(detectFormat({ name, data: empty })).toBe('eml');
    expect(detectFormat({ name: 'a.msg', data: empty })).toBe('msg');
    const tnef = bytes(new Uint8Array([0x78, 0x9f, 0x3e, 0x22, 1, 0]));
    expect(detectFormat({ name: 'winmail.dat', data: tnef })).toBe('msg');
    expect(detectFormat({ name: 'readings.dat', data: text('1;2') })).toBe('dat');
  });
});

it('names the same day wherever the reader is', () => {
  expect(formatDay(Date.UTC(2017, 1, 19))).toContain('19');
});

it('writes sizes for people', () => {
  expect([0, 1023, 1024, 5 * 1024 * 1024].map(formatSize)).toEqual(['0 B', '1023 B', '1.0 KB', '5.0 MB']);
});
