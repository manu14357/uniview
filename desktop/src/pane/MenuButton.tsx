import { useRef, type ReactNode } from 'react';
import type { Action, Point } from '../types';

export type ShowMenu = (at: Point, actions: readonly Action[]) => void;

/** When a menu was closed. The press that closes the menu of a button is not to open it again. */
let closedAt = -Infinity;
export const menuHasClosed = () => (closedAt = performance.now());

interface MenuButtonProps {
  label: string;
  icon?: ReactNode;
  /** Words beside the icon, which a narrow pane leaves out. */
  text?: string;
  className?: string;
  isOff?: boolean;
  isOn?: boolean;
  actions: () => readonly Action[];
  showMenu: ShowMenu;
}

/** A button that opens a menu below it. */
export function MenuButton({ label, icon, text, className = 'tool', isOff, isOn, actions, showMenu }: MenuButtonProps) {
  const hasJustClosed = useRef(false);
  return (
    <button
      type="button"
      className={className}
      title={label}
      aria-label={label}
      aria-haspopup="menu"
      aria-pressed={isOn}
      disabled={isOff}
      onPointerDown={() => (hasJustClosed.current = performance.now() - closedAt < 100)}
      onClick={(event) => {
        const wasOpen = hasJustClosed.current;
        hasJustClosed.current = false;
        // A click of the keyboard has no press before it.
        if (wasOpen && event.detail > 0) return;
        const { left, bottom } = event.currentTarget.getBoundingClientRect();
        showMenu({ x: left, y: bottom + 4 }, actions());
      }}
    >
      {icon}
      {text && <span className="pane-command-text">{text}</span>}
    </button>
  );
}
