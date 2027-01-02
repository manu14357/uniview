import type { ReactNode } from 'react';
import { CloudIcon, DesktopIcon, DiskIcon, DocumentsIcon, DownloadsIcon, FolderIcon, NetworkIcon, PicturesIcon } from '../icons';
import { formatSize } from '../state/formats';
import type { Drive } from '../types';
import { MusicIcon, StickIcon, VideosIcon } from './icons';
import { PhoneIcon } from '../remote/icons';
import { freeShare, roomOf } from './places';

const ICONS: Record<string, (props: { size?: number }) => ReactNode> = {
  desktop: DesktopIcon,
  sharedDesktop: DesktopIcon,
  cloud: CloudIcon,
  documents: DocumentsIcon,
  downloads: DownloadsIcon,
  pictures: PicturesIcon,
  music: MusicIcon,
  videos: VideosIcon,
  disk: DiskIcon,
  removable: StickIcon,
  network: NetworkIcon,
  phone: PhoneIcon,
};

export function PlaceIcon({ kind, size = 18 }: { kind: string; size?: number }) {
  const Icon = ICONS[kind] ?? FolderIcon;
  return <Icon size={size} />;
}

/** `412 GB free of 1 TB`, or nothing for a drive that does not tell. */
export const roomText = (drive: Drive): string => (drive.total > 0 ? `${formatSize(drive.free)} free of ${formatSize(drive.total)}` : '');

/** How full a drive is. The words beside it say the same. */
export function RoomBar({ drive }: { drive: Drive }) {
  const share = freeShare(drive);
  if (share === null) return null;
  return (
    <span className="placeicon-room" data-room={roomOf(drive)} aria-hidden="true">
      <span style={{ width: `${(1 - share) * 100}%` }} />
    </span>
  );
}
