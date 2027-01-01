import type { Entry } from '../entry';
import { ArchiveLook } from './ArchiveLook';
import { FactsLook } from './FactsLook';
import { MediaLook } from './MediaLook';
import { TextLook } from './TextLook';
import { ViewerLook } from './ViewerLook';
import { lookOf } from './what';

/** Whatever it is, shown as well as it can be. Each file needs a `key` of its own. */
export function Look({ entry, theme, isSmall }: { entry: Entry; theme: 'light' | 'dark'; isSmall?: boolean }) {
  switch (lookOf(entry)) {
    case 'viewer':
      return <ViewerLook entry={entry} theme={theme} />;
    case 'video':
    case 'sound':
      return <MediaLook entry={entry} isSmall={isSmall} />;
    case 'text':
      return <TextLook entry={entry} theme={theme} isSmall={isSmall} />;
    case 'archive':
    case 'folder':
      return <ArchiveLook entry={entry} theme={theme} isSmall={isSmall} />;
    case 'facts':
      return <FactsLook entry={entry} theme={theme} />;
  }
}
