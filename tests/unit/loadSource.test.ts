import { afterEach, describe, expect, it, vi } from 'vitest';
import { LARGE, PIECE, piecesOf, type Part } from '../../src/core/largeFile';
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

describe('a large file', () => {
  afterEach(() => vi.unstubAllGlobals());

  /** Numbers that tell where they are, to check that nothing is lost or moved. */
  function content(size: number) {
    const words = new Uint32Array(size / 4);
    for (let i = 0; i < words.length; i++) words[i] = i;
    return new Uint8Array(words.buffer);
  }
  const bytes = content(LARGE + 1000);
  const isSame = (a: ArrayBuffer) => Buffer.compare(new Uint8Array(a), bytes) === 0;

  it.each([
    ['a file', new File([bytes], 'a.step')],
    ['a buffer', bytes.buffer],
    ['a part of a buffer', new Uint8Array(Buffer.concat([new Uint8Array(4), bytes, new Uint8Array(4)]).buffer, 4, bytes.byteLength)],
  ])('comes in pieces from %s', async (_name, source) => {
    const { data, large } = await loadSource(source, { fileName: 'a.step', signal: signal() });
    expect(data.byteLength).toBeLessThan(100_000);
    expect(large!.size).toBe(bytes.byteLength);
    const sizes: number[] = [];
    for await (const piece of large!.pieces()) sizes.push(piece instanceof Blob ? piece.size : piece.byteLength);
    expect(sizes).toEqual([PIECE, PIECE, 1000]);
    expect(isSame(await large!.whole())).toBe(true);
  });

  /** A server that sends chunks of an odd size. */
  function serve(headers: Record<string, string> = {}) {
    const answer = () => {
      let at = 0;
      const body = new ReadableStream<Uint8Array>({
        pull(controller) {
          if (at >= bytes.byteLength) controller.close();
          else controller.enqueue(bytes.slice(at, (at += 1_000_003)));
        },
      });
      return new Response(body, { headers: { 'content-length': String(bytes.byteLength), ...headers } });
    };
    const fetch = vi.fn(async () => answer());
    vi.stubGlobal('fetch', fetch);
    return fetch;
  }

  it('is read while it is downloaded, and downloaded again if it is needed again', async () => {
    const fetch = serve();
    const { data, large } = await loadSource('https://example.com/a.step', { signal: signal() });
    expect(new Uint32Array(data)[5000]).toBe(5000);
    const seen: number[] = [];
    expect(isSame(await large!.whole((fraction) => seen.push(fraction)))).toBe(true);
    expect(seen.at(-1)).toBe(1);
    expect(fetch).toHaveBeenCalledTimes(1);
    expect(isSame(await (await large!.toBlob()).arrayBuffer())).toBe(true);
    expect(fetch).toHaveBeenCalledTimes(2);
  });

  it('has the right size in the end, also when it was packed for the way', async () => {
    serve({ 'content-length': String(LARGE) });
    const { large } = await loadSource('https://example.com/a.step', { signal: signal() });
    await large!.whole();
    expect(large!.size).toBe(bytes.byteLength);
  });

  it('says that the download broke off', async () => {
    const body = new ReadableStream<Uint8Array>({
      start: (controller) => controller.enqueue(new Uint8Array(100_000)),
      pull: (controller) => controller.error(new TypeError('network error')),
    });
    vi.stubGlobal('fetch', async () => new Response(body, { headers: { 'content-length': String(LARGE) } }));
    const { large } = await loadSource('https://example.com/a.step', { signal: signal() });
    await expect(large!.whole()).rejects.toThrow(FetchError);
  });

  describe('of which only parts are needed', () => {
    const PARTS: Part[] = [new Uint8Array([1, 2, 3]), [4000, 5000], [5000, 9000], [10_000, 10_004], [40_000_000, 60_000_000]];
    const expected = Buffer.concat(PARTS.map((part) => (part instanceof Uint8Array ? part : bytes.subarray(...part))));

    /** A server that sends parts, as `change` says. */
    function serveParts(change: (range: Response) => Response = (range) => range) {
      const cancel = vi.fn();
      const ranges: string[] = [];
      const answer = async (_url: string, { headers }: { headers?: Record<string, string> }) => {
        const common = { etag: '"1"', 'accept-ranges': 'bytes' };
        if (!headers) {
          const body = new ReadableStream<Uint8Array>({ start: (controller) => controller.enqueue(bytes.slice(0, 100_000)), cancel });
          return new Response(body, { headers: { ...common, 'content-length': String(bytes.byteLength) } });
        }
        ranges.push(headers.Range);
        const [from, to] = headers.Range.match(/\d+/g)!.map(Number);
        const range = { ...common, 'content-range': `bytes ${from}-${to}/${bytes.byteLength}` };
        return change(new Response(bytes.slice(from, to + 1), { status: 206, headers: range }));
      };
      vi.stubGlobal('fetch', answer);
      return { ranges, cancel };
    }
    const open = async () => (await loadSource('https://example.com/a.jt', { signal: signal() })).large!;

    it('asks for these, neighbours together, and stops the download', async () => {
      const { ranges, cancel } = serveParts();
      const seen: number[] = [];
      const block = await (await open()).take!(PARTS, (fraction) => seen.push(fraction));
      expect(Buffer.compare(new Uint8Array(block as ArrayBuffer), expected)).toBe(0);
      expect(ranges).toEqual(['bytes=4000-10003', 'bytes=40000000-56777215', 'bytes=56777216-59999999']);
      expect(cancel).toHaveBeenCalled();
      expect(seen.at(-1)).toBe(1);
    });

    it.each<[string, (range: Response) => Response]>([
      ['sends the whole file', () => new Response('all of it')],
      ['has another version by now', ({ body, status, headers }) => new Response(body, { status, headers: { ...Object.fromEntries(headers), etag: '"2"' } })],
      ['sends less', ({ status, headers }) => new Response('less', { status, headers })],
    ])('fails when the server %s', async (_title, change) => {
      serveParts(change);
      await expect((await open()).take!(PARTS)).rejects.toThrow(FetchError);
    });

    it('does not ask a server that does not offer it', async () => {
      serve();
      expect((await open()).take).toBeUndefined();
    });
  });

  it('is not downloaded further when nobody reads on', async () => {
    const cancel = vi.fn();
    const body = new ReadableStream<Uint8Array>({
      pull: (controller) => controller.enqueue(new Uint8Array(PIECE)),
      cancel,
    });
    for await (const piece of piecesOf(body.getReader())) {
      expect(piece.byteLength).toBe(PIECE);
      break;
    }
    expect(cancel).toHaveBeenCalled();
  });
});
