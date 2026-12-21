import { useEffect, useMemo, useState } from 'react';
import { usePublishControls } from '../../core/controls';
import { useLatest } from '../../core/hooks';
import type { RendererProps } from '../../core/types';
import { CodeIcon } from '../../ui/icons';
import { ToolButton } from '../../ui/Toolbar';
import { decodeParts } from '../../utils/encoding';
import { hasRemoteContent, SafeFrame } from './SafeFrame';
import { useTextViewer } from './TextView';

export default function HtmlRenderer({ data, fileName, onReady }: RendererProps) {
  const { parts, encoding } = useMemo(() => decodeParts(data), [data]);
  const text = parts[0];
  // A page too large for one string is only shown as its source.
  const canShowPage = parts.length === 1;
  const [wantsSource, setSource] = useState(false);
  const source = wantsSource || !canShowPage;
  const [allowRemote, setAllowRemote] = useState(false);
  const remote = useMemo(() => hasRemoteContent(text), [text]);

  const sourceToggle = canShowPage && (
    <ToolButton label={source ? 'Show page' : 'Show HTML source'} active={source} onClick={() => setSource((v) => !v)}>
      <CodeIcon />
    </ToolButton>
  );
  const viewer = useTextViewer(parts, { defaultWrap: false, extraTools: sourceToggle });
  usePublishControls(source ? viewer.controls : { tools: sourceToggle });

  const ready = useLatest(onReady);
  useEffect(() => {
    const title = /<title[^<>]*>[^<]*<\/title>/i.exec(text)?.[0] ?? '';
    // The parser knows what `&amp;` and its like stand for.
    const { title: words } = new DOMParser().parseFromString(title, 'text/html');
    ready.current({ pageCount: 1, title: words || undefined, version: encoding });
  }, [text, encoding, ready]);

  if (source) return viewer.element;
  return (
    <div className="uv-html">
      {remote && !allowRemote && (
        <div className="uv-notice">
          <span>Images and styles from the web are blocked to protect your privacy.</span>
          <button type="button" className="uv-link" onClick={() => setAllowRemote(true)}>
            Load them
          </button>
        </div>
      )}
      <SafeFrame html={text} title={fileName} allowRemote={allowRemote} />
    </div>
  );
}
