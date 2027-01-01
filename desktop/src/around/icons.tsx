import type { ReactNode } from 'react';

const icon = (shape: ReactNode) =>
  function Icon({ size = 18 }: { size?: number }) {
    return (
      <svg viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        {shape}
      </svg>
    );
  };

export const PlusIcon = icon(<path d="M12 5v14M5 12h14" />);
export const PauseIcon = icon(<path d="M9 6v12M15 6v12" />);
export const ResumeIcon = icon(<path d="M8 5.500v13L18.500 12z" />);
export const DownIcon = icon(<path d="M5 9l7 7 7-7" />);
export const UnfoldIcon = icon(<path d="M5 15l7-7 7 7" />);
export const ArrowIcon = icon(<path d="M5 12h14M13 6l6 6-6 6" />);
export const WarningIcon = icon(<path d="M12 4L3 20h18zM12 10v4.500M12 17.200h.01" />);
export const StickIcon = icon(<path d="M7 10h10v10H7zM9.500 10V4h5v6M12 14v2" />);
export const MusicIcon = icon(<path d="M9 17V5l10-1.500v11.500M6.500 14.500a2.500 2.500 0 1 0 0 5 2.500 2.500 0 0 0 0-5zM16.500 12.500a2.500 2.500 0 1 0 0 5 2.500 2.500 0 0 0 0-5z" />);
export const VideosIcon = icon(<path d="M4 6h11v12H4zM15 10.500l5-3v9l-5-3" />);
