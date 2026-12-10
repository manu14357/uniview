import { useEffect, useMemo, useState } from 'react';
import { usePublishControls } from '../../core/controls';
import { useLatest } from '../../core/hooks';
import type { RendererProps } from '../../core/types';
import { CodeIcon } from '../../ui/icons';
import { ToolButton } from '../../ui/Toolbar';
import { decodeText, formatJson, rtfToText } from '../../utils/text';
import { useTextViewer } from './TextView';

const PROSE = new Set(['txt', 'md', 'rtf']);
/** Pretty-printing larger JSON would hold up the page for too long. */
const MAX_FORMAT_BYTES = 30 * 1024 * 1024;

export default function TextRenderer({ data, format, onReady }: RendererProps) {
  const decoded = useMemo(() => decodeText(data), [data]);
  const pretty = useMemo(
    () => (format === 'json' && data.byteLength <= MAX_FORMAT_BYTES ? formatJson(decoded.text) : null),
    [format, data, decoded],
  );
  const plain = useMemo(() => (format === 'rtf' ? rtfToText(decoded.text) : null), [format, decoded]);
  const [showRaw, setShowRaw] = useState(false);

  const text = showRaw ? decoded.text : (pretty ?? plain ?? decoded.text);
  const alternative = pretty !== null || plain !== null;
  const viewer = useTextViewer(text, {
    defaultWrap: PROSE.has(format),
    extraTools: alternative ? (
      <ToolButton
        label={showRaw ? (pretty !== null ? 'Show formatted JSON' : 'Show document text') : 'Show raw source'}
        active={showRaw}
        onClick={() => setShowRaw((v) => !v)}
      >
        <CodeIcon />
      </ToolButton>
    ) : undefined,
  });
  usePublishControls(viewer.controls);

  const ready = useLatest(onReady);
  useEffect(() => {
    ready.current({ pageCount: 1, version: decoded.encoding });
  }, [decoded, ready]);

  return viewer.element;
}
