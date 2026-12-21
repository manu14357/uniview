import { afterEach, describe, expect, it, vi } from 'vitest';
import { FetchError, identityOfResponse, loadSource, nameFromDisposition, nameFromUrl } from '../../src/core/loadSource';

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

describe('identityOfResponse', () => {
  const answer = (headers: Record<string, string>) => new Response('', { headers });
  const etag = { etag: '"v1"', 'content-length': '5' };
  const url = 'https://example.com/a.step';

  it('tells versions of a file apart', () => {
    const first = identityOfResponse(url, answer(etag));
    expect(first).toBeDefined();
    expect(identityOfResponse(`${url}#part`, answer(etag))).toBe(first);
    expect(identityOfResponse(url, answer({ ...etag, etag: '"v2"' }))).not.toBe(first);
    expect(identityOfResponse(`${url}?id=2`, answer(etag))).not.toBe(first);
    expect(identityOfResponse(url, answer({ 'last-modified': 'Mon, 21 Dec 2026 10:00:00 GMT' }))).toBeDefined();
  });

  it('knows a file whose address is signed anew', () => {
    const signed = (query: string) => identityOfResponse(`${url}?id=1&${query}`, answer(etag));
    expect(signed('X-Amz-Date=1&X-Amz-Signature=aa')).toBe(signed('X-Amz-Date=2&X-Amz-Signature=bb'));
    expect(signed('se=1&sig=aa')).toBe(signed('se=2&sig=bb'));
    expect(signed('se=1')).not.toBe(signed('se=2')); // not a signature by itself
  });

  it('says nothing when the server does not tell the version, or wants nothing kept', () => {
    expect(identityOfResponse(url, answer({ 'content-length': '5' }))).toBeUndefined();
    expect(identityOfResponse(url, answer({ ...etag, 'cache-control': 'private, no-store' }))).toBeUndefined();
    expect(identityOfResponse('blob:https://example.com/1-2', answer(etag))).toBeUndefined();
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

  it('does not read a file that is known', async () => {
    const old = new File(['hello'], 'a.step', { lastModified: 1_700_000_000_000 });
    const asked: [string, number][] = [];
    const isKnown = (answer: boolean) => (identity: string, size: number) => {
      asked.push([identity, size]);
      return Promise.resolve(answer);
    };
    const known = await loadSource(old, { signal: signal(), isKnown: isKnown(true) });
    expect([known.data.byteLength, known.name, known.identity]).toEqual([0, 'a.step', asked[0][0]]);
    expect(asked[0][1]).toBe(5);
    const other = await loadSource(old, { signal: signal(), isKnown: isKnown(false) });
    expect(other.data.byteLength).toBe(5);

    // Files that the page makes have the time of that as their date.
    const made = await loadSource(new File(['hello'], 'a.step'), { signal: signal(), isKnown: isKnown(true) });
    expect([made.data.byteLength, made.identity, asked.length]).toEqual([5, undefined, 2]);

    let cancelled = false;
    const body = new ReadableStream({ cancel: () => void (cancelled = true) });
    vi.stubGlobal('fetch', () => Promise.resolve(new Response(body, { headers: { etag: '"1"', 'content-length': '9' } })));
    const far = await loadSource('https://example.com/a.step', { signal: signal(), isKnown: isKnown(true) });
    expect([far.data.byteLength, far.name, cancelled]).toEqual([0, 'a.step', true]);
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
