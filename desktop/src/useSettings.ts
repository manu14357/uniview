import { useCallback, useEffect, useState } from 'react';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { showSystemIcons } from './icon/shown';
import type { ChangeSettings } from './props';
import { accentIn } from './settings/list';
import { goodSettings, type Settings, type Theme } from './state/settings';

const read = (name: string): unknown => {
  try {
    return JSON.parse(localStorage.getItem(name) ?? 'null');
  } catch {
    return null;
  }
};

/** What was chosen in a version of the app that had only a few settings. */
function before(): unknown {
  const browser = (read('browser') ?? {}) as Record<string, unknown>;
  return {
    theme: read('theme'),
    hasSidebar: read('sidebar'),
    hasFileProperties: read('properties'),
    hasPreview: browser.hasDetails,
    view: browser.layout === 'list' ? 'details' : browser.layout,
    sort: browser.sort,
    isReversed: browser.isReversed,
  };
}

function useDark(theme: Theme): boolean {
  const [isDark, setIsDark] = useState(() => matchMedia('(prefers-color-scheme: dark)').matches);
  useEffect(() => {
    const media = matchMedia('(prefers-color-scheme: dark)');
    const update = () => setIsDark(media.matches);
    media.addEventListener('change', update);
    return () => media.removeEventListener('change', update);
  }, []);
  return theme === 'dark' || (theme === 'auto' && isDark);
}

/** The settings, which the whole window follows at once. */
export function useSettings(): { settings: Settings; change: ChangeSettings; theme: 'light' | 'dark' } {
  const [settings, setSettings] = useState(() => goodSettings(read('settings') ?? before()));
  const theme = useDark(settings.theme) ? 'dark' : 'light';
  const change = useCallback((next: Partial<Settings>) => setSettings((now) => ({ ...now, ...next })), []);
  useEffect(() => localStorage.setItem('settings', JSON.stringify(settings)), [settings]);
  // All windows of the app look and work the same.
  useEffect(() => {
    const onStorage = ({ key }: StorageEvent) => key === 'settings' && setSettings(goodSettings(read('settings')));
    window.addEventListener('storage', onStorage);
    return () => window.removeEventListener('storage', onStorage);
  }, []);

  const { accent, density, hasAnimations, hasStripes, textSize } = settings;
  useEffect(() => {
    const root = document.documentElement;
    root.dataset.theme = theme;
    root.dataset.density = density;
    root.toggleAttribute('data-still', !hasAnimations);
    root.toggleAttribute('data-stripes', hasStripes);
    const shown = accent && accentIn(accent, theme);
    for (const [name, value] of [
      ['--accent', shown],
      ['--accent-soft', shown && `color-mix(in srgb, ${shown} 14%, transparent)`],
      ['--accent-text', shown && theme === 'light' ? '#ffffff' : ''],
    ]) {
      if (value) root.style.setProperty(name, value);
      else root.style.removeProperty(name);
    }
  }, [theme, density, hasAnimations, hasStripes, accent]);
  useEffect(() => showSystemIcons(settings.hasSystemIcons), [settings.hasSystemIcons]);
  useEffect(() => {
    getCurrentWindow()
      .setTheme(settings.theme === 'auto' ? null : settings.theme)
      .catch(() => undefined);
  }, [settings.theme, theme]);
  useEffect(() => void getCurrentWebview().setZoom(textSize / 100).catch(() => undefined), [textSize]);
  return { settings, change, theme };
}
