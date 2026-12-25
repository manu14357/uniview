import { describe, expect, it } from 'vitest';
import { TooLargeError } from '../../src/core/largeFile';
import { FetchError } from '../../src/core/loadSource';
import type { ViewerError } from '../../src/core/types';
import { explain, formatSize, reportUrl } from '../../src/ui/problem';

const error = (message: string, more: Partial<ViewerError> = {}): ViewerError => ({ code: 'PARSE_FAILED', message, ...more });
const fetched = (status?: number) => {
  const cause = new FetchError('Could not download the file.', status);
  return error(cause.message, { code: 'FETCH_FAILED', cause });
};

describe('what a person is told', () => {
  it('keeps the words of an engine that explains itself', () => {
    for (const message of [
      'This PDF is damaged or not a PDF file.',
      'This is not an IGES file, or it is damaged.',
      'This is not a Parasolid file that can be read.',
      'This file is not a SolidWorks part or assembly, or it is damaged.',
    ]) {
      expect(explain(error(message))).toEqual({ tone: 'fault', title: 'This file could not be opened', text: message, canRetry: true });
    }
  });

  it('keeps the words of programmers for the details', () => {
    for (const message of [
      "Cannot read properties of undefined (reading 'x')",
      'data.toBlob is not a function',
      'model is not iterable',
      'null is not an object (evaluating x.y)',
      'unreachable',
      'memory access out of bounds',
      'Maximum call stack size exceeded',
      'TypeError: x',
    ]) {
      const { title, text, detail } = explain(error(message));
      expect(detail).toBe(message);
      expect(title + text).not.toContain(message);
    }
    expect(explain(error('odd', { cause: new TypeError('odd') })).detail).toBe('odd');
  });

  it('tells a lack of memory from a file that is too large', () => {
    const buffer = "Failed to execute 'postMessage' on 'Worker': The ArrayBuffer/ArrayBufferView size exceeds the supported range.";
    for (const message of ['Array buffer allocation failed', 'Invalid array length', buffer]) {
      expect(explain(error(message))).toMatchObject({ title: 'Not enough memory for this file', detail: message });
    }
    const cause = new TooLargeError(3e9);
    expect(explain(error(cause.message, { cause }))).toMatchObject({ tone: 'limit', text: expect.stringContaining('3.0 GB') as string, canRetry: false });
  });

  it('says what a server answered', () => {
    const titles = [404, 403, 503, 418, undefined].map((status) => explain(fetched(status)).title);
    expect(titles).toEqual([
      'The file was not found',
      'You have no access to this file',
      'The server has a problem',
      'The file could not be downloaded',
      'The file could not be downloaded',
    ]);
  });
});

describe('the report', () => {
  it('says what is needed, but not the name or address of the file', () => {
    const url = reportUrl(error('"Secret plan.dwg" at https://example.com/a?key=1 is damaged.', { format: 'dwg' }), { name: 'Secret plan.dwg', size: 2_217_338_794 });
    const { origin, pathname, searchParams } = new URL(url);
    expect(origin + pathname).toBe('https://github.com/manu14357/uniview/issues/new');
    const body = searchParams.get('body')!;
    expect(searchParams.get('title')).toBe('DWG: This file could not be opened');
    expect(body).toContain('PARSE_FAILED');
    expect(body).toContain('2.2 GB');
    expect(url + body).not.toMatch(/secret|example\.com|key=1/i);
  });

  it('stays short enough for an address', () => {
    expect(reportUrl(error('x '.repeat(9999))).length).toBeLessThan(4000);
  });

  it('writes sizes as people do', () => {
    expect([0, 999, 1500, 21_000_000, 2_217_338_794].map(formatSize)).toEqual(['0 bytes', '999 bytes', '1.5 KB', '21 MB', '2.2 GB']);
  });
});
