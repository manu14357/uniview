/**
 * Stands in for `@tauri-apps/api`, which only the desktop app has installed:
 * the tests of its parts run without it, as there is no app to talk to.
 */
const noApp = () => Promise.reject(new Error('There is no app in the tests.'));

export const invoke = noApp;
export const listen = noApp;
export class Channel {}
export const getCurrentWebview = () => ({ onDragDropEvent: noApp });
export const getCurrentWindow = () => ({});
