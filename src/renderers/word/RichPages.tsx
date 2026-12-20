import { lazy, Suspense, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { ControlsContext, usePublishControls } from '../../core/controls';
import { useLatest } from '../../core/hooks';
import type { RendererProps } from '../../core/types';
import { CodeIcon } from '../../ui/icons';
import { LoadingPanel } from '../../ui/Panels';
import { ToolButton } from '../../ui/Toolbar';
import { readRichText } from '../email/emailClient';
import { pageText } from '../text/RichText';
import { useTextViewer } from '../text/TextView';

const WordRenderer = lazy(() => import('./WordRenderer'));

/** An RTF document as the pages it is printed on, or as plain text that can be searched. */
export function RichPages(props: RendererProps) {
  const { onReady } = props;
  const [plain, setPlain] = useState(false);
  const toolbar = useContext(ControlsContext);
  const reported = useRef(false);
  const toggle = useMemo(
    () => (
      <ToolButton
        label={plain ? 'Show formatted document' : 'Show as plain text'}
        active={plain}
        onClick={() => setPlain(!plain)}
      >
        <CodeIcon />
      </ToolButton>
    ),
    [plain],
  );
  // The pages bring their own controls; the switch to plain text is added to them.
  const controls = useMemo(
    () =>
      toolbar && {
        ...toolbar,
        set: (next: Parameters<typeof toolbar.set>[0]) => toolbar.set({ ...next, tools: toggle }),
      },
    [toolbar, toggle],
  );
  if (plain) return <PlainWords {...props} toggle={toggle} />;
  return (
    <ControlsContext.Provider value={controls}>
      <Suspense fallback={<LoadingPanel label="Opening document…" />}>
        <WordRenderer
          {...props}
          onReady={(info) => {
            // The pages come back after the plain text: that is no new document.
            if (!reported.current) onReady(info);
            reported.current = true;
          }}
        />
      </Suspense>
    </ControlsContext.Provider>
  );
}

function PlainWords({ data, format, onFail, toggle }: RendererProps & { toggle: ReactNode }) {
  const [text, setText] = useState<string | null>(null);
  const fail = useLatest(onFail);
  useEffect(() => {
    let current = true;
    // The worker gets a copy: the bytes are still needed, for saving the file.
    readRichText(data.slice(0)).then(
      (html) => current && setText(pageText(html)),
      (cause: unknown) => {
        if (!current) return;
        const message = cause instanceof Error ? cause.message : 'This document could not be read.';
        fail.current({ code: 'PARSE_FAILED', message, format, cause });
      },
    );
    return () => {
      current = false;
    };
  }, [data, format, fail]);
  const viewer = useTextViewer(text ?? '', { defaultWrap: true, extraTools: toggle });
  usePublishControls(viewer.controls);
  return text === null ? <LoadingPanel label="Reading document…" /> : viewer.element;
}
