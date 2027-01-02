import type { ReactNode } from 'react';

const icon = (shape: ReactNode) =>
  function Icon({ size = 18 }: { size?: number }) {
    return (
      <svg viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        {shape}
      </svg>
    );
  };

export const SendIcon = icon(<path d="M20 4L4 10.500l6.500 3L20 4zM20 4l-6.500 16-3-6.500" />);
export const PackIcon = icon(<path d="M4 8h16v12H4zM4 8l2-4h12l2 4M10 12h4" />);
export const LogoIcon = icon(<path d="M12 3 4 7.5v9L12 21l8-4.5v-9zM4 7.5l8 4.5 8-4.5M12 12v9" />);
export const HomeIcon = icon(<path d="M4 11l8-7 8 7v8a1 1 0 0 1-1 1h-4v-6H9v6H5a1 1 0 0 1-1-1z" />);
export const FolderIcon = icon(<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />);
export const DesktopIcon = icon(<path d="M4 5h16v11H4zM9 20h6M12 16v4" />);
export const CloudIcon = icon(<path d="M7 18.500a4 4 0 0 1-.6-7.950 5.500 5.500 0 0 1 10.600-1.400A4.700 4.700 0 0 1 17.200 18.500z" />);
export const DocumentsIcon = icon(<path d="M7 3h7l4 4v14H7zM14 3v4h4M10 12h5M10 16h5" />);
export const DownloadsIcon = icon(<path d="M12 4v11M7.5 11l4.5 4.5 4.5-4.5M5 20h14" />);
export const PicturesIcon = icon(<path d="M4 5h16v14H4zM4 16l5-5 4 4 2-2 5 5M15.5 9h.01" />);
export const DiskIcon = icon(<path d="M4 14h16v5H4zM6 14l2-8h8l2 8M16.5 16.5h.01" />);
export const NetworkIcon = icon(<path d="M8 4h8v6H8zM4 15h6v5H4zM14 15h6v5h-6zM12 10v2.500M7 15v-2.500h10V15" />);
export const PinIcon = icon(<path d="M9 4h6l-1 6 3 3H7l3-3zM12 13v7" />);
export const BackIcon = icon(<path d="M15 5l-7 7 7 7" />);
export const ForwardIcon = icon(<path d="M9 5l7 7-7 7" />);
export const UpIcon = icon(<path d="M12 19V5M6 11l6-6 6 6" />);
export const RefreshIcon = icon(<path d="M20 11a8 8 0 1 0-2.300 6.300M20 5v6h-6" />);
export const SearchIcon = icon(<path d="M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM16 16l4.500 4.500" />);
export const GridIcon = icon(<path d="M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z" />);
export const ListIcon = icon(<path d="M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01" />);
export const PanelIcon = icon(<path d="M4 5h16v14H4zM14.500 5v14" />);
export const SidebarIcon = icon(<path d="M4 5h16v14H4zM9.500 5v14" />);
export const CloseIcon = icon(<path d="M6 6l12 12M18 6L6 18" />);
export const SettingsIcon = icon(
  <path d="M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM19.400 13.500a7.600 7.600 0 0 0 0-3l2-1.500-2-3.400-2.300 1a7.600 7.600 0 0 0-2.600-1.500L14.200 2.600h-4.400l-.3 2.500a7.600 7.600 0 0 0-2.600 1.500l-2.300-1-2 3.400 2 1.500a7.600 7.600 0 0 0 0 3l-2 1.500 2 3.400 2.300-1a7.600 7.600 0 0 0 2.600 1.500l.3 2.500h4.400l.3-2.500a7.600 7.600 0 0 0 2.600-1.500l2.300 1 2-3.400z" />,
);
export const RevealIcon = icon(<path d="M3 9V7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v2M3 9v8a2 2 0 0 0 2 2h6M17 14.500a2.500 2.500 0 1 0 0 5 2.500 2.500 0 0 0 0-5zM19 19l2 2" />);
export const CopyIcon = icon(<path d="M9 9h11v11H9zM5 15H4V4h11v1" />);
export const ExternalIcon = icon(<path d="M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5" />);
export const OpenIcon = icon(<path d="M12 16V4M7 9l5-5 5 5M4 16v3a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-3" />);
export const InfoIcon = icon(<path d="M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16zM12 11v5M12 8h.01" />);
export const ClockIcon = icon(<path d="M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16zM12 8v4.500l3 2" />);
export const CheckIcon = icon(<path d="M5 12.500l4.500 4.500L19 7.500" />);
