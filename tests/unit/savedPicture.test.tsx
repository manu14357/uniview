// @vitest-environment jsdom
import { Blob as NodeBlob, File as NodeFile } from 'node:buffer';
import { StrictMode } from 'react';
import { cleanup, configure, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { UniView } from '../../src/core/UniView';
import { png, solidWorks } from './savedFiles';

const drawPicture = vi.hoisted(() => vi.fn().mockResolvedValue(null));
vi.mock('../../src/preview/drawnPicture', () => ({ drawPicture }));

const drawn = vi.fn();
/** What the canvas of the test shows: a picture, or only white. */
let isWhite = false;

// The first test also loads the viewers, which takes a slow computer more than the usual second.
configure({ asyncUtilTimeout: 4000 });

beforeAll(() => {
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
  vi.stubGlobal('IntersectionObserver', class { observe() {} unobserve() {} disconnect() {} });
  vi.stubGlobal('Blob', NodeBlob); // jsdom's has no stream()
  vi.stubGlobal('createImageBitmap', async () => ({ width: 640, height: 480, close: () => undefined }));
  HTMLCanvasElement.prototype.getContext = (() => ({
    drawImage: drawn,
    // White, with a black model of 200 × 100 pixels at 300, 50.
    getImageData: (_x: number, _y: number, width: number, height: number) => {
      const data = new Uint8ClampedArray(width * height * 4).fill(255);
      for (let y = 50; y < 150 && !isWhite; y++) for (let x = 300; x < 500; x++) data.fill(0, (y * width + x) * 4, (y * width + x) * 4 + 3);
      return { data };
    },
  })) as never;
});
beforeEach(() => {
  drawn.mockClear();
  isWhite = false;
});
afterEach(cleanup);

const part = () => new Uint8Array(solidWorks([{ name: 'PreviewPNG', data: png(640, 480) }]));
const bare = () => new Uint8Array(solidWorks([{ name: 'Contents', data: new Uint8Array(300) }]));
const picture = async (container: HTMLElement) => {
  await waitFor(() => expect(container.querySelector('.uv-saved canvas')).not.toBeNull());
  return container.querySelector<HTMLCanvasElement>('.uv-saved canvas')!;
};

describe('previewImg', () => {
  it('shows the saved picture and tells of it once', async () => {
    const onLoad = vi.fn();
    const file = part();
    const { container } = render(
      <StrictMode>
        <UniView file={file} fileName="pump.sldasm" previewImg onLoad={onLoad} />
      </StrictMode>,
    );
    const canvas = await picture(container);
    // Without the empty space around the model, whose colour goes on around the picture.
    expect([canvas.width, canvas.height]).toEqual([204, 104]);
    expect(drawn.mock.lastCall!.slice(1)).toEqual([-298, -48]);
    expect(container.querySelector<HTMLElement>('.uv-saved')!.style.background).toBe('rgb(255, 255, 255)');
    await new Promise((done) => setTimeout(done, 50));
    expect(onLoad).toHaveBeenCalledTimes(1);
    expect(onLoad.mock.calls[0][0]).toMatchObject({ format: 'sldasm', fileName: 'pump.sldasm', fileSize: file.length, pageCount: 1, preview: 'picture' });
    expect(container.querySelector('.uv-load-time')?.textContent).toMatch(/ ms$/);
    expect(screen.getByRole('button', { name: 'Download original file' })).not.toBeNull();
  });

  it.each([['there is none', bare, false], ['it is white', part, true]])('says so if %s, and still leads to the model', async (_, file, white) => {
    isWhite = white;
    const onLoad = vi.fn();
    render(<UniView file={file()} fileName="pump.sldprt" previewImg onLoad={onLoad} />);
    await screen.findByText('No preview picture in this file');
    expect(onLoad.mock.calls[0][0]).toMatchObject({ preview: 'none' });
    expect(screen.getByRole('button', { name: 'Open 3D model' })).not.toBeNull();
  });

  it('opens the model when asked to, and shows the picture of the next file', async () => {
    const { container, rerender } = render(<UniView file={part()} fileName="a.sldprt" previewImg />);
    await picture(container);
    fireEvent.click(screen.getByRole('button', { name: 'Open 3D model' }));
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Open 3D model' })).toBeNull());
    rerender(<UniView file={part()} fileName="b.sldprt" previewImg />);
    await screen.findByRole('button', { name: 'Open 3D model' });
  });

  it('has an icon in the toolbar that opens the model, or on the picture if there is no toolbar', async () => {
    const file = part();
    const { container, rerender } = render(<UniView file={file} fileName="a.sldprt" previewImg />);
    const buttons = () => ['.uv-toolbar', '.uv-saved'].map((place) => container.querySelectorAll(`${place} .uv-open-model`).length);
    await picture(container);
    await waitFor(() => expect(buttons()).toEqual([1, 0]));
    const button = screen.getByRole('button', { name: 'Open 3D model' });
    expect([button.title, button.textContent]).toEqual(['Open 3D model', '']);
    rerender(<UniView file={file} fileName="a.sldprt" previewImg toolbar={false} />);
    expect(buttons()).toEqual([0, 1]);
  });

  it('shows everything else as always', async () => {
    const onLoad = vi.fn();
    const text = new TextEncoder().encode('hello');
    const { rerender } = render(<UniView file={text} fileName="a.txt" previewImg onLoad={onLoad} />);
    await waitFor(() => expect(onLoad).toHaveBeenCalledTimes(1));
    // Without a name only the content tells what it is.
    rerender(<UniView file={new TextEncoder().encode('<!doctype html><html><p>hello</p></html>')} previewImg onLoad={onLoad} />);
    await waitFor(() => expect(onLoad).toHaveBeenCalledTimes(2));
    expect(onLoad.mock.calls.map(([info]) => [info.format, info.preview])).toEqual([['txt', undefined], ['html', undefined]]);
  });

  it('shows what went wrong with a download, and tries again', async () => {
    const answers = [new Response('', { status: 404 }), new Response(part())];
    vi.stubGlobal('fetch', async () => answers.shift());
    const onError = vi.fn();
    const { container } = render(<UniView file="https://example.com/a.sldprt" previewImg onError={onError} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Try again' }));
    expect(onError.mock.calls[0][0]).toMatchObject({ code: 'FETCH_FAILED' });
    await picture(container);
  });
});

describe('previewLimit', () => {
  const step = () => new TextEncoder().encode(`ISO-10303-21;\nHEADER;${' '.repeat(100)}\nENDSEC;`);
  it.each([
    ['1 GB', 'from the page', step, undefined, 1e9],
    ['1 GB', "on the user's computer", () => new NodeFile([step()], 'a.stp') as unknown as File, undefined, 1e9],
    ['what the app says', 'from the page', step, 200e6, 200e6],
  ])('allows %s for a picture of a file %s', async (_, __, file, limit, most) => {
    vi.stubGlobal('Worker', class {});
    drawPicture.mockClear();
    render(<UniView file={file()} fileName="a.stp" previewImg previewLimit={limit} />);
    await waitFor(() => expect(drawPicture).toHaveBeenCalledTimes(1));
    expect(drawPicture.mock.calls[0][2]).toMatchObject({ most });
    await screen.findByText('No preview picture in this file');
  });

  it('says so when a file is too large for one', async () => {
    vi.stubGlobal('Worker', class {});
    render(<UniView file={step()} fileName="a.stp" previewImg previewLimit={50} />);
    await screen.findByText(/^This file is too large for a preview/);
    expect(screen.getByRole('button', { name: 'Open 3D model' })).toBeTruthy();
  });
});
