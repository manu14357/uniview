import type { ReactNode } from 'react';

const icon = (shape: ReactNode) =>
  function Icon({ size = 18 }: { size?: number }) {
    return (
      <svg viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        {shape}
      </svg>
    );
  };

export const PlayIcon = icon(<path d="M8 5v14l11-7z" />);
export const PauseIcon = icon(<path d="M9 5.500v13M15 5.500v13" />);
export const LoudIcon = icon(<path d="M4 9.500v5h3.500L12 18.500v-13L7.500 9.500zM15.500 9a4.200 4.200 0 0 1 0 6M18 6.500a8 8 0 0 1 0 11" />);
export const QuietIcon = icon(<path d="M4 9.500v5h3.500L12 18.500v-13L7.500 9.500zM16 9.500l5 5M21 9.500l-5 5" />);
export const LoopIcon = icon(<path d="M5 12V9.500A2.500 2.500 0 0 1 7.500 7H18M15 4l3 3-3 3M19 12v2.500a2.500 2.500 0 0 1-2.500 2.500H6M9 20l-3-3 3-3" />);
export const WholeIcon = icon(<path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5" />);
export const WrapIcon = icon(<path d="M4 6h16M4 12h13a3 3 0 0 1 0 6h-5M14 15.500L11.500 18l2.500 2.500M4 18h3" />);
export const SidesIcon = icon(<path d="M4 5h16v14H4zM12 5v14" />);
export const OverIcon = icon(<path d="M4 5h16v14H4zM12 3v18M9 10l-2 2 2 2M15 10l2 2-2 2" />);
export const LinesIcon = icon(<path d="M4 6h6M4 12h6M4 18h6M14 6h6M14 12h3M14 18h6" />);
