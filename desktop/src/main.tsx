import { createRoot } from 'react-dom/client';
import { getCurrentWindow } from '@tauri-apps/api/window';
import '../../src/styles.css';
import { preloadCad, preloadModel, preloadPdf, preloadSheet, preloadSlides, preloadWord } from '../../src';
import { api, setAddress } from './api';
import { App } from './App';
import { Finder, FINDER } from './everywhere/Finder';
import { waitForLook, whenLookedAt } from './everywhere/look';
import { Guard } from './Guard';
import './app.css';
import './motion.css';
import './small.css';

/** Gets ready for the formats people open most, one after the other, once there is nothing else to do. */
async function prepare() {
  await preloadModel();
  for (const format of ['sldprt', 'ipt', 'step']) await preloadModel(format);
  await preloadCad();
  for (const next of [preloadPdf, preloadSheet, preloadWord, preloadSlides]) await next();
}

const start = await api.start();
setAddress(start.address);
await waitForLook(start.isHidden);
const isFinder = getCurrentWindow().label === FINDER;
createRoot(document.getElementById('root')!).render(<Guard name="UniView">{isFinder ? <Finder start={start} /> : <App start={start} />}</Guard>);
// The window comes with the page in it. A hidden window gives no frames to wait for.
setTimeout(() => void api.showWindow(), 30);
// The small window shows no files, and a window that waits for later keeps little in memory.
if (!isFinder) void whenLookedAt().then(() => setTimeout(() => void prepare().catch(() => undefined), 1500));
