import { UniView } from '../../../src';
import { urlOf } from '../api';
import type { Entry } from '../entry';
import { WantedParts } from '../PartsChip';
import { useParts } from '../useParts';
import './look.css';

/** A file in the viewer, as in a tab. */
export function ViewerLook({ entry, theme }: { entry: Entry; theme: 'light' | 'dark' }) {
  const url = urlOf(entry);
  const { resolveFile, round, ...parts } = useParts(entry);
  return (
    <div className="file-stage">
      <UniView key={`${url} ${round}`} file={url} fileName={entry.name} theme={theme} allowDownload={false} resolveFile={resolveFile} className="file-viewer" />
      {parts.missing.length > 0 && <WantedParts {...parts} />}
    </div>
  );
}
