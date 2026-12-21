// @vitest-environment jsdom
import { StrictMode } from 'react';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { UniView } from '../../src/core/UniView';
import type { SupportedFormat } from '../../src/core/types';

beforeAll(() => {
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
  vi.stubGlobal('IntersectionObserver', class { observe() {} unobserve() {} disconnect() {} });
  // jsdom's files cannot be read as a whole.
  Blob.prototype.arrayBuffer ??= function (this: Blob) {
    return new Promise((resolve) => {
      const reader = new FileReader();
      reader.onload = () => {
        const bytes = new Uint8Array(reader.result as ArrayBuffer);
        const copy = new Uint8Array(bytes.length); // of the buffers that this test knows
        copy.set(bytes);
        resolve(copy.buffer);
      };
      reader.readAsArrayBuffer(this);
    });
  };
});
afterEach(cleanup);

const text = (name: string, content = 'hello') => new File([content], name);

function show(file: File, props: { format?: SupportedFormat } = {}, strict = false) {
  const onLoad = vi.fn();
  const onError = vi.fn();
  const view = <UniView file={file} onLoad={onLoad} onError={onError} {...props} />;
  return { onLoad, onError, ...render(strict ? <StrictMode>{view}</StrictMode> : view) };
}

describe('UniView', () => {
  it('reports a file once, also in strict mode', async () => {
    const { onLoad, onError } = show(text('a.txt'), {}, true);
    await waitFor(() => expect(onLoad).toHaveBeenCalled());
    await new Promise((done) => setTimeout(done, 50));
    expect(onLoad).toHaveBeenCalledTimes(1);
    expect(onLoad.mock.calls[0][0]).toMatchObject({ format: 'txt', fileName: 'a.txt', fileSize: 5 });
    expect(onError).not.toHaveBeenCalled();
  });

  it('reports each file that follows', async () => {
    const onLoad = vi.fn();
    const { rerender } = render(<UniView file={text('a.txt')} onLoad={onLoad} />);
    await waitFor(() => expect(onLoad).toHaveBeenCalledTimes(1));
    rerender(<UniView file={text('b.log')} onLoad={onLoad} />);
    await waitFor(() => expect(onLoad).toHaveBeenCalledTimes(2));
    expect(onLoad.mock.lastCall![0]).toMatchObject({ fileName: 'b.log' });
  });

  // A page that shows the attachments of strangers must not go down with one.
  it('keeps the page alive for files with strange endings and formats it does not know', async () => {
    const { onError } = show(text('a.constructor'));
    await waitFor(() => expect(onError).toHaveBeenCalledTimes(1));
    expect(onError.mock.calls[0][0]).toMatchObject({ code: 'UNKNOWN_FORMAT' });
    for (const format of ['nonsense', 'constructor', 'YML']) {
      const { onLoad } = show(text('a.txt'), { format: format as SupportedFormat });
      await waitFor(() => expect(onLoad).toHaveBeenCalledTimes(1));
      expect(onLoad.mock.calls[0][0].format).toBe(format === 'YML' ? 'yaml' : 'txt');
    }
  });

  it('says that a file is empty, whatever it is called', async () => {
    for (const name of ['a.pdf', 'a.dwg', 'a.glb', 'unknown']) {
      const { onError } = show(text(name, ''));
      await waitFor(() => expect(onError).toHaveBeenCalledTimes(1));
      expect(onError.mock.calls[0][0]).toMatchObject({ code: 'PARSE_FAILED', message: 'This file is empty.' });
    }
    const { onLoad } = show(text('a.txt', ''));
    await waitFor(() => expect(onLoad).toHaveBeenCalledTimes(1));
  });

  it('shows the name of a file, not its whole address, while it loads', () => {
    vi.stubGlobal('fetch', () => new Promise(() => undefined));
    render(<UniView file="https://example.com/a/plan.pdf?token=secret" />);
    expect(screen.getByRole('region').getAttribute('aria-label')).toBe('Viewer: plan.pdf');
    render(<UniView file="data:text/plain,hello" />);
    expect(screen.getByRole('region', { name: 'Viewer: document' })).not.toBeNull();
  });

  it('tells how long a file took, and nothing for one that failed', async () => {
    const { container, onLoad, rerender } = show(text('a.txt'));
    await waitFor(() => expect(onLoad).toHaveBeenCalled());
    const time = () => container.querySelector('.uv-load-time');
    expect(time()?.textContent).toMatch(/^[\d,]+ ms$/);
    expect(time()?.hasAttribute('data-running')).toBe(false);
    rerender(<UniView file={text('b.constructor')} />);
    await waitFor(() => expect(container.querySelector('[role=alert]')).not.toBeNull());
    expect(time()).toBeNull();
  });

  it('leaves the keys of a viewer inside it alone', async () => {
    const { onLoad, container } = show(text('a.txt'));
    await waitFor(() => expect(onLoad).toHaveBeenCalled());
    const root = container.querySelector('.uv-root')!;
    const size = () => container.querySelector<HTMLElement>('.uv-text-scroll')!.style.fontSize;
    const before = size();
    const inner = document.createElement('div');
    inner.className = 'uv-root';
    root.querySelector('.uv-body')!.append(inner);
    fireEvent.keyDown(inner, { key: '+' });
    expect(size()).toBe(before);
    fireEvent.keyDown(root, { key: '+' });
    expect(size()).not.toBe(before);
    inner.remove();
  });
});
