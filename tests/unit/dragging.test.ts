// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { getDraggedFile, hasDraggedFile, setDraggedFile } from '../../src/core/dragging';

/** What a browser has for a drag. */
class Transfer {
  effectAllowed = '';
  private readonly kept = new Map<string, string>();
  setData = (kind: string, value: string) => void this.kept.set(kind.toLowerCase(), value);
  getData = (kind: string) => this.kept.get(kind.toLowerCase()) ?? '';
  get types() {
    return [...this.kept.keys()];
  }
}
const drag = () => new Transfer() as unknown as DataTransfer;

afterEach(() => vi.unstubAllGlobals());

describe('a file that is dragged out of the viewer', () => {
  it('is given to another place of the page by its address', () => {
    const data = drag();
    setDraggedFile(data, '/api/files/7?size=full', 'pump: v2.stp');
    expect(hasDraggedFile(data)).toBe(true);
    expect(getDraggedFile(data)).toEqual({ name: 'pump: v2.stp', url: 'http://localhost:3000/api/files/7?size=full' });
    // For a folder of the computer, under a name that it can have.
    expect(data.getData('DownloadURL')).toBe('application/octet-stream:pump_ v2.stp:http://localhost:3000/api/files/7?size=full');
    expect(data.effectAllowed).toBe('copy');
  });

  it('takes the name from the address, or from the file', () => {
    const data = drag();
    setDraggedFile(data, 'https://example.com/a/My%20part.ipt?key=1');
    expect(getDraggedFile(data)!.name).toBe('My part.ipt');
    vi.stubGlobal('URL', Object.assign(URL, { createObjectURL: () => 'blob:1', revokeObjectURL: () => undefined }));
    const file = new File(['x'], 'bolt.step');
    setDraggedFile(data, file);
    expect(getDraggedFile(data)).toEqual({ name: 'bolt.step', file });
  });

  it('is known to the page also where the browser loses it, until the drag ends', () => {
    setDraggedFile(drag(), '/api/files/7', 'pump.stp');
    const lost = drag();
    expect(hasDraggedFile(lost)).toBe(true);
    expect(getDraggedFile(lost)).toEqual({ name: 'pump.stp', url: 'http://localhost:3000/api/files/7' });
    document.dispatchEvent(new Event('dragend'));
    expect([hasDraggedFile(lost), getDraggedFile(lost)]).toEqual([false, null]);
  });

  it('is nothing for other drags', () => {
    document.dispatchEvent(new Event('dragend'));
    const data = drag();
    expect([hasDraggedFile(data), getDraggedFile(data)]).toEqual([false, null]);
    data.setData('application/x-uniview-file', '{"id":"99","name":"from another page.stp"}');
    expect(getDraggedFile(data)).toBeNull();
  });
});
