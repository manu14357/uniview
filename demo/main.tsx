import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { getDraggedFile, hasDraggedFile } from '../src';
import '../src/styles.css';
import App from './App';
import './index.css';

// For the console, and the tests: a place of the page that takes a file dragged by its name.
Object.assign(window, { getDraggedFile, hasDraggedFile });

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
