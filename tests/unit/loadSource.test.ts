import { afterEach, describe, expect, it, vi } from 'vitest';
import { FetchError, loadSource, nameFromDisposition, nameFromUrl } from '../../src/core/loadSource';

const signal = () => new AbortController().signal;

describe('nameFromUrl', () => {
  it('takes the decoded last path segment', () => {
    expect(nameFromUrl('https://example.com/a/b/Floor%20Plan.dwg?v=2')).toBe('Floor Plan.dwg');
    expect(nameFromUrl('/samples/report.pdf')).toBe('report.pdf');
    expect(nameFromUrl('https://example.com/')).toBe('document');
    expect(nameFromUrl('https://example.com/100%.pdf')).toBe('100%.pdf');
  });

  it('does not take content or a number for a name', () => {
    expect(nameFromUrl('data:image/png;base64,iVBO/Rw0.pdf')).toBe('document');
    expect(nameFromUrl('blob:https://example.com/53ad00e6-aa6c')).toBe('document');
  });
});

describe('nameFromDisposition', () => {
  it('reads plain and RFC 5987 file names', () => {
    expect(nameFromDisposition('attachment; filename="plan.dxf"')).toBe('plan.dxf');
    expect(nameFromDisposition("attachment; filename*=UTF-8''%C3%BCbersicht.pdf")).toBe('übersicht.pdf');
    expect(nameFromDisposition('inline')).toBeNull();
    expect(nameFromDisposition(null)).toBeNull();
  });
});

describe('loadSource', () => {
  afterEach(() => vi.unstubAllGlobals());

  it('copies array buffers and typed arrays', async () => {
    const original = new Uint8Array([1, 2, 3, 4]);
    const fromView = await loadSource(original.subarray(1, 3), { fileName: 'x.bin', signal: signal() });
    expect(Array.from(new Uint8Array(fromView.data))).toEqual([2, 3]);
    const fromBuffer = await loadSource(original.buffer, { signal: signal() });
    expect(fromBuffer.data).not.toBe(original.buffer);
    expect(fromBuffer.data.byteLength).toBe(4);
  });

  it('keeps the name and type of files', async () => {
    const file = new File(['hello'], 'notes.txt', { type: 'text/plain' });
    const loaded = await loadSource(file, { signal: signal() });
    expect(loaded.name).toBe('notes.txt');
    expect(loaded.mime).toBe('text/plain');
    expect(new TextDecoder().decode(loaded.data)).toBe('hello');
  });

  it('fetches URLs, naming them from the response headers', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => new Response('abc', { headers: { 'content-disposition': 'attachment; filename="real.csv"', 'content-type': 'text/csv' } })),
    );
    const loaded = await loadSource('https://example.com/download?id=1', { signal: signal() });
    expect(loaded.name).toBe('real.csv');
    expect(loaded.mime).toBe('text/csv');
    expect(loaded.data.byteLength).toBe(3);
  });

  it('explains in plain words why a download failed', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => Promise.reject(new TypeError('Load failed'))));
    const refused = await loadSource('https://example.com/x.pdf', { signal: signal() }).catch((e: unknown) => e);
    expect(refused).toBeInstanceOf(FetchError);
    expect(refused).toMatchObject({ message: expect.stringContaining('could not be downloaded'), cause: new TypeError('Load failed') });

    const broken = () => new ReadableStream({ pull: (c) => c.error(new TypeError('network error')) });
    for (const length of ['10', '9000000']) {
      vi.stubGlobal('fetch', vi.fn(async () => new Response(broken(), { headers: { 'content-length': length } })));
      const reading = loadSource('https://example.com/x.pdf', { signal: signal(), onProgress: () => undefined });
      const cut = await reading.catch((e: unknown) => e);
      expect(cut).toBeInstanceOf(FetchError);
      expect(cut).toMatchObject({ message: expect.stringContaining('broke off') });
    }
  });

  it('reports HTTP errors', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response('missing', { status: 404, statusText: 'Not Found' })));
    await expect(loadSource('https://example.com/x.pdf', { signal: signal() })).rejects.toBeInstanceOf(FetchError);
  });
});
