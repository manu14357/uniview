import type { DragEvent } from 'react';
import { api } from './api';
import { isRemote } from './remote/address';
import { dragFar } from './remote/farDrag';

const WIDTH = 176;
const PICTURE = 96;

let isOut = false;
/** A file of this app is on its way out: it is not meant when it passes over the app's own window. */
export const isDraggingOut = () => isOut;

/** What goes along with the pointer: the picture of the file, if it has one, and its name. */
function pictureOf(name: string, picture: HTMLCanvasElement | null, isDark: boolean): number[] {
  const canvas = document.createElement('canvas');
  const height = (picture ? PICTURE : 0) + 30;
  canvas.width = WIDTH;
  canvas.height = height;
  const context = canvas.getContext('2d')!;
  context.fillStyle = isDark ? '#1a1f29' : '#ffffff';
  context.fillRect(0, 0, WIDTH, height);
  if (picture) {
    const shrink = Math.min((WIDTH - 12) / picture.width, (PICTURE - 12) / picture.height);
    const [width, tall] = [picture.width * shrink, picture.height * shrink];
    context.drawImage(picture, (WIDTH - width) / 2, (PICTURE - tall) / 2, width, tall);
  }
  context.fillStyle = isDark ? '#e8eaee' : '#161a21';
  context.font = '600 12px "Segoe UI", system-ui, sans-serif';
  context.textAlign = 'center';
  let text = name;
  while (text.length > 4 && context.measureText(text).width > WIDTH - 16) text = `${text.slice(0, -2)}…`.replace(/…+$/, '…');
  context.fillText(text, WIDTH / 2, height - 11);
  context.strokeStyle = isDark ? '#3a4352' : '#cdd2da';
  context.strokeRect(0.5, 0.5, WIDTH - 1, height - 1);
  return Array.from(atob(canvas.toDataURL('image/png').split(',')[1]), (letter) => letter.charCodeAt(0));
}

/** Goes on with a drag as one of the system: the files can then be dropped on any program. */
export function dragOut(event: DragEvent<HTMLElement>, name: string, paths: string[], onProblem: (cause: unknown) => void) {
  // The browser's own drag only knows pages.
  event.preventDefault();
  if (isOut) return;
  isOut = true;
  if (paths.some(isRemote)) return dragFar(paths, () => (isOut = false));
  const picture = event.currentTarget.querySelector<HTMLCanvasElement>('.tile canvas');
  api
    .dragOut(paths, pictureOf(name, picture, document.documentElement.dataset.theme === 'dark'))
    .catch(onProblem)
    .finally(() => setTimeout(() => (isOut = false), 200)); // the window hears of the drop a moment later
}
