import { useEffect, useMemo, useState } from 'react';
import { usePublishControls } from '../../core/controls';
import { useLatest } from '../../core/hooks';
import type { RendererProps } from '../../core/types';
import { CodeIcon } from '../../ui/icons';
import { ToolButton } from '../../ui/Toolbar';
import { decodeText } from '../../utils/encoding';
import { formatJson } from './formatJson';
import { RichText } from './RichText';
import { useTextViewer } from './TextView';

const PROSE = new Set(['txt', 'md', 'rtf']);
/** Formatting larger JSON would hold up the page for too long. */
const MAX_FORMAT_BYTES = 30 * 1024 * 1024;

const isRichText = (data: ArrayBuffer) =>
  new TextDecoder('windows-1252').decode(data.slice(0, 64)).trimStart().startsWith('{\\rtf');

export default function TextRenderer(props: RendererProps) {
  // Some programs save plain text under the name of a rich one.
  const rich = props.format === 'rtf' && isRichText(props.data);
  return rich ? <RichText {...props} /> : <PlainText {...props} />;
}

function PlainText({ data, format, onReady }: RendererProps) {
  const decoded = useMemo(() => decodeText(data), [data]);
  const pretty = useMemo(
    () => (format === 'json' && data.byteLength <= MAX_FORMAT_BYTES ? formatJson(decoded.text) : null),
    [format, data, decoded],
  );
  const [showRaw, setShowRaw] = useState(false);

  const viewer = useTextViewer(showRaw ? decoded.text : (pretty ?? decoded.text), {
    defaultWrap: PROSE.has(format),
    extraTools:
      pretty === null ? undefined : (
        <ToolButton
          label={showRaw ? 'Show formatted JSON' : 'Show raw source'}
          active={showRaw}
          onClick={() => setShowRaw((v) => !v)}
        >
          <CodeIcon />
        </ToolButton>
      ),
  });
  usePublishControls(viewer.controls);

  const ready = useLatest(onReady);
  useEffect(() => {
    ready.current({ pageCount: 1, version: decoded.encoding });
  }, [decoded, ready]);

  return viewer.element;
}
