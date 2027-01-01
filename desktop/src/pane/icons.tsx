import type { ReactNode } from 'react';

const icon = (shape: ReactNode) =>
  function Icon({ size = 18 }: { size?: number }) {
    return (
      <svg viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        {shape}
      </svg>
    );
  };

export const NewIcon = icon(<path d="M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16zM12 8.500v7M8.500 12h7" />);
export const CutIcon = icon(<path d="M7 15.500a2.500 2.500 0 1 0 0 5 2.500 2.500 0 0 0 0-5zM17 15.500a2.500 2.500 0 1 0 0 5 2.500 2.500 0 0 0 0-5zM8.500 16L16 4M15.500 16L8 4" />);
export const PasteIcon = icon(<path d="M9 5H5v16h14V5h-4M9 3h6v4H9zM9 12h6M9 16h4" />);
export const RenameIcon = icon(<path d="M4 20l1-4L16 5l3 3L8 19zM13.500 7.500l3 3M14 20h6" />);
export const TrashIcon = icon(<path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5" />);
export const ExtractIcon = icon(<path d="M4 13v7h16v-7M12 15V4M8 8l4-4 4 4" />);
export const SortIcon = icon(<path d="M7 5v14M4 16l3 3 3-3M13 6h7M13 12h5M13 18h3" />);
export const GroupIcon = icon(<path d="M4 5h10M4 12h10M4 19h10M18 4v5M18 15v5" />);
export const DetailsIcon = icon(<path d="M4 6h16M4 12h16M4 18h16M14 6v12" />);
export const ColumnsIcon = icon(<path d="M4 5h16v14H4zM9.500 5v14M14.500 5v14" />);
export const SplitIcon = icon(<path d="M4 5h16v14H4zM12 5v14" />);
export const MoreIcon = icon(<path d="M6 12h.01M12 12h.01M18 12h.01" />);
export const FilterIcon = icon(<path d="M4 6h16M7 12h10M10 18h4" />);
export const LinkIcon = icon(<path d="M7 17L17 7M9 7h8v8" />);
export const DownIcon = icon(<path d="M6 9l6 6 6-6" />);
export const WallIcon = icon(<path d="M4 5h9v6H4zM16 5h4v6h-4zM4 14h4v5H4zM11 14h9v5h-9z" />);
export const FilmIcon = icon(<path d="M8 5v14l11-7z" />);
