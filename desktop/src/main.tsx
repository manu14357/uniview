import { createRoot } from 'react-dom/client';
import '../../src/styles.css';
import { preloadCad, preloadModel, preloadPdf, preloadSheet, preloadSlides, preloadWord } from '../../src';
import { api, setAddress } from './api';
import { App } from './App';
import './app.css';

/** Gets ready for the formats people open most, one after the other, once there is nothing else to do. */
async function prepare() {
  await preloadModel();
  for (const format of ['sldprt', 'ipt', 'step']) await preloadModel(format);
  await preloadCad();
  for (const next of [preloadPdf, preloadSheet, preloadWord, preloadSlides]) await next();
}

const start = await api.start();
setAddress(start.address);
createRoot(document.getElementById('root')!).render(<App start={start} />);
// The window comes with the page in it. A hidden window gives no frames to wait for.
setTimeout(() => void api.showWindow(), 30);
setTimeout(() => void prepare().catch(() => undefined), 1500);
