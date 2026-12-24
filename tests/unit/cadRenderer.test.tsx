// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import CadRenderer from '../../src/renderers/cad/CadRenderer';
import type { WorkerRequest, WorkerResponse } from '../../src/renderers/cad/protocol';

// jsdom has no WebGL.
vi.mock('../../src/renderers/cad/CadView', () => ({
  CadView: class {
    onViewChange = () => () => undefined;
    onCursor = () => () => undefined;
    setPalette() {}
    setScene() {}
    setLineweights() {}
    destroy() {}
  },
}));

/** Reads every drawing, and crashes with the layout "Crash" the first time. */
class CrashingWorker {
  static made = 0;
  static asked: string[] = [];
  onmessage: ((event: { data: WorkerResponse }) => void) | null = null;
  private readonly number = ++CrashingWorker.made;

  postMessage(message: WorkerRequest) {
    const say = (data: WorkerResponse) => setTimeout(() => this.onmessage?.({ data }));
    const scene = (layout: string) =>
      ({
        ...{ layout, paper: null, segmentCount: 1, layerNames: [], patterns: new Float32Array(), pictures: [] },
        notes: layout === 'Layout1' ? ['1 object is not shown.', 'Another note.'] : [],
      }) as never;
    if (message.type === 'open') {
      const info = { version: '', entityCount: 1, layouts: ['Model', 'Layout1', 'Crash'], layers: [] } as never;
      say({ type: 'opened', id: message.id, docId: 1, info, readMs: 1 });
      say({ type: 'scene', id: message.sceneId, scene: scene('Model') });
    } else if (message.type === 'compile') {
      CrashingWorker.asked.push(`${message.layout} in worker ${this.number}`);
      if (message.layout === 'Crash') say({ type: 'error', id: message.id, message: 'unreachable', fatal: true });
      else say({ type: 'scene', id: message.id, scene: scene(message.layout) });
    }
  }
  terminate() {
    this.onmessage = null;
  }
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe('CadRenderer', () => {
  it('opens its drawing again after the engine stopped', async () => {
    vi.stubGlobal('Worker', CrashingWorker);
    const props = { fileName: 'a.dwg', format: 'dwg', theme: 'light', initialPage: 1, onReady: vi.fn(), onFail: vi.fn() } as const;
    render(<CadRenderer data={new ArrayBuffer(8)} {...props} />);
    const isReady = (name: string) => waitFor(() => expect(screen.getByRole<HTMLButtonElement>('tab', { name }).disabled).toBe(false));
    await isReady('Crash');
    fireEvent.click(screen.getByRole('tab', { name: 'Crash' }));
    await waitFor(() => expect(CrashingWorker.asked).toHaveLength(1));
    await isReady('Layout1');
    fireEvent.click(screen.getByRole('tab', { name: 'Layout1' }));
    await waitFor(() => expect(screen.getByRole('tab', { name: 'Layout1' }).getAttribute('aria-selected')).toBe('true'));
    expect(CrashingWorker.asked).toEqual(['Crash in worker 1', 'Layout1 in worker 2']);
    expect(props.onFail).not.toHaveBeenCalled();
    // What the engine says is missing of a sheet.
    expect(screen.getByRole('note').textContent).toBe('1 object is not shown.');
    expect(screen.getByRole('note').title).toContain('Another note.');
  });
});
