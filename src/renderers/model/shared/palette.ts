import type { ModelPalette } from './ModelView';

export function modelPalette(theme: 'light' | 'dark'): ModelPalette {
  return theme === 'dark'
    ? { background: '#12161d', part: '#9fb0c6', edge: '#05070a', accent: '#6b9bff' }
    : { background: '#f4f6f9', part: '#a9b8ca', edge: '#1f2733', accent: '#2563eb' };
}
