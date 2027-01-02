import { useEffect, useLayoutEffect, useRef, type RefObject } from 'react';

const CAN_FOCUS = 'button:not(:disabled), input:not(:disabled), select:not(:disabled), [tabindex]:not([tabindex="-1"])';

/**
 * For a page that covers the window, but has menus and questions of the window above it: it has the keys while it is
 * there, and afterwards the focus is back where it was. Once it is ready, the element with `data-first` gets the focus.
 */
export function useFullPage(page: RefObject<HTMLElement>, isReady: boolean, onClose: () => void) {
  useLayoutEffect(() => {
    const before = document.activeElement;
    page.current?.focus({ preventScroll: true });
    return () => {
      if (before instanceof HTMLElement && before !== document.body) before.focus({ preventScroll: true });
    };
  }, [page]);
  useEffect(() => {
    if (isReady && (document.activeElement === page.current || document.activeElement === document.body)) page.current?.querySelector<HTMLElement>('[data-first]')?.focus({ preventScroll: true });
  }, [page, isReady]);
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent) => {
      const target = event.target as Element | null;
      // A menu or a question above it has its keys for itself.
      if (event.defaultPrevented || document.querySelector('dialog[open], .menu-level') || (target !== document.body && !page.current?.contains(target))) return;
      if (event.key === 'Escape') {
        event.preventDefault();
        close.current();
      } else if (event.key === 'Tab' && !event.ctrlKey && !event.altKey) {
        const all = [...page.current!.querySelectorAll<HTMLElement>(CAN_FOCUS)].filter((element) => element.tabIndex >= 0);
        const at = all.indexOf(target as HTMLElement);
        if (!all.length || (event.shiftKey ? at > 0 : at >= 0 && at < all.length - 1)) return;
        event.preventDefault();
        all[event.shiftKey ? all.length - 1 : 0].focus();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [page]);
}
