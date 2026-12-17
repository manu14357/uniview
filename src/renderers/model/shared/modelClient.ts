import { engineUrl } from '../engineUrls';
import type { ModelScene, WorkerRequest, WorkerResponse } from './protocol';

type Pending = { resolve: (value: WorkerResponse) => void; reject: (error: Error) => void };

let worker: Worker | null = null;
const pending = new Map<number, Pending>();
let nextId = 1;

function resetWorker(reason: Error) {
  worker?.terminate();
  worker = null;
  for (const entry of pending.values()) entry.reject(reason);
  pending.clear();
}

function getWorker(): Worker {
  if (worker) return worker;
  const created = new Worker(new URL('./model.worker.ts', import.meta.url), { type: 'module', name: 'uniview-model' });
  created.onmessage = ({ data: message }: MessageEvent<WorkerResponse>) => {
    const entry = pending.get(message.id);
    pending.delete(message.id);
    if (message.type !== 'error') {
      entry?.resolve(message);
      return;
    }
    entry?.reject(new Error(message.message));
    if (message.fatal) resetWorker(new Error('The 3D engine stopped and was restarted.'));
  };
  created.onerror = (event) => {
    event.preventDefault();
    resetWorker(new Error(event.message || 'The 3D engine failed to start.'));
  };
  worker = created;
  return created;
}

function ask(request: Omit<WorkerRequest, 'id' | 'wasmUrl'>, transfer: Transferable[] = []): Promise<WorkerResponse> {
  const id = nextId++;
  const answer = new Promise<WorkerResponse>((resolve, reject) => pending.set(id, { resolve, reject }));
  getWorker().postMessage({ ...request, id, wasmUrl: engineUrl(request.engine) } satisfies WorkerRequest, transfer);
  return answer;
}

/** Read a 3D file in the worker. `bytes` is transferred. */
export async function openModel(engine: string, fileName: string, bytes: ArrayBuffer) {
  const response = await ask({ type: 'open', engine, fileName, bytes }, [bytes]);
  if (response.type !== 'model') throw new Error('Unexpected 3D engine response.');
  return response as { scene: ModelScene; readMs: number };
}

/** Start the worker and load an engine, so that a file only has to be read. */
export async function prepareModelEngine(engine: string): Promise<void> {
  await ask({ type: 'prepare', engine, fileName: '' });
}
