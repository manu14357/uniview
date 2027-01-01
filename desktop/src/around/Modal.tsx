import { useLayoutEffect, useRef, type KeyboardEvent, type ReactNode } from 'react';
import './around.css';

interface ModalProps {
  className: string;
  label: string;
  onCancel: () => void;
  /** A click beside it is a no. Not where something typed would be lost. */
  closesOutside?: boolean;
  /** It hears all keys itself, also Escape. */
  ownsKeys?: boolean;
  children: ReactNode;
}

const CAN_FOCUS = 'button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), a[href], [tabindex]:not([tabindex="-1"])';

/**
 * A dialog that the rest of the window waits for. The element with
 * `data-first` has the focus at the start; afterwards it is back where it was.
 */
export function Modal({ className, label, onCancel, closesOutside = false, ownsKeys = false, children }: ModalProps) {
  const ref = useRef<HTMLDialogElement>(null);
  useLayoutEffect(() => {
    const dialog = ref.current!;
    const before = document.activeElement;
    dialog.showModal();
    dialog.querySelector<HTMLElement>('[data-first]')?.focus();
    return () => {
      // First closed: until then nothing behind it takes the focus.
      dialog.close();
      if (before instanceof HTMLElement && before !== document.body && document.activeElement !== before) before.focus({ preventScroll: true });
    };
  }, []);

  const onKeyDown = (event: KeyboardEvent<HTMLDialogElement>) => {
    if (event.key === 'Tab' && !event.ctrlKey && !event.altKey) {
      const all = [...event.currentTarget.querySelectorAll<HTMLElement>(CAN_FOCUS)].filter((element) => element.offsetParent !== null);
      if (!all.length) return;
      const at = all.indexOf(document.activeElement as HTMLElement);
      const isLeaving = event.shiftKey ? at <= 0 : at === all.length - 1;
      if (isLeaving) {
        event.preventDefault();
        all[event.shiftKey ? all.length - 1 : 0].focus();
      }
    }
    if (ownsKeys) return;
    // What is behind it must not hear of a key.
    event.stopPropagation();
    if (event.key === 'Escape') {
      event.preventDefault();
      onCancel();
    }
  };

  return (
    <dialog
      ref={ref}
      className={`modal ${className}`}
      aria-label={label}
      onCancel={(event) => {
        event.preventDefault();
        if (!ownsKeys) onCancel();
      }}
      onKeyDown={onKeyDown}
      onPointerDown={(event) => closesOutside && event.target === event.currentTarget && onCancel()}
    >
      {children}
    </dialog>
  );
}
