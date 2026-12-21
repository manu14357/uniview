import { useEffect, useMemo, useState } from 'react';
import { usePublishControls } from '../../core/controls';
import { useLatest } from '../../core/hooks';
import type { LargeFile } from '../../core/largeFile';
import { FetchError } from '../../core/loadSource';
import type { RendererProps } from '../../core/types';
import { LoadingPanel } from '../../ui/Panels';
import { decodePieces } from '../../utils/encoding';
import { TextRows } from './rows';
import { useTextViewer } from './TextView';

/** Text of any size, read piece by piece so that the page stays usable meanwhile. */
export function LargeText({ large, format, defaultWrap, onReady, onFail }: RendererProps & { large: LargeFile; defaultWrap: boolean }) {
  const [rows, setRows] = useState<TextRows | null>(null);
  const [progress, setProgress] = useState(0);
  const callbacks = useLatest({ onReady, onFail });

  useEffect(() => {
    let isGone = false;
    let read = new TextRows();
    let size = 0;
    const pieces = async function* () {
      for await (const piece of large.buffers()) {
        if (isGone) return;
        yield piece;
        size += piece.byteLength;
        setProgress(Math.min(size / large.size, 1));
      }
    };
    const restart = () => {
      read = new TextRows();
      size = 0;
    };
    decodePieces(pieces, (text) => read.add(text), restart).then(
      (encoding) => {
        if (isGone) return;
        read.finish();
        setRows(read);
        callbacks.current.onReady({ pageCount: 1, version: encoding });
      },
      (cause: unknown) => {
        if (isGone) return;
        const message = cause instanceof Error ? cause.message : 'This text could not be read.';
        callbacks.current.onFail({ code: cause instanceof FetchError ? 'FETCH_FAILED' : 'PARSE_FAILED', message, format, cause });
      },
    );
    return () => {
      isGone = true;
    };
  }, [large, format, callbacks]);

  const viewer = useTextViewer(useMemo(() => rows ?? TextRows.of(''), [rows]), { defaultWrap });
  usePublishControls(rows ? viewer.controls : {});
  return rows ? viewer.element : <LoadingPanel label="Reading text…" progress={progress} />;
}
