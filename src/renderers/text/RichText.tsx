import { useEffect, useMemo, useState } from 'react';
import { usePublishControls } from '../../core/controls';
import { useLatest } from '../../core/hooks';
import type { RendererProps } from '../../core/types';
import { CodeIcon } from '../../ui/icons';
import { LoadingPanel } from '../../ui/Panels';
import { ToolButton } from '../../ui/Toolbar';
import { readRichText } from '../email/emailClient';
import { SafeFrame } from './SafeFrame';
import { useTextViewer } from './TextView';

/** The look of a page for what the document itself does not say. */
const PAGE_STYLE =
  '<style>html{background:#fff;color:#000}body{max-width:50em;margin:0 auto;padding:32px;font:16px/1.35 "Times New Roman",serif}</style>';

/** The words of a page, a line for each paragraph and row, for searching and copying. */
export function pageText(html: string): string {
  // A parsed document is not shown: it loads nothing and runs nothing.
  const page = new DOMParser().parseFromString(html, 'text/html');
  for (const line of page.querySelectorAll('br')) line.replaceWith('\n');
  for (const cell of page.querySelectorAll('td:not(:last-child)')) cell.append('\t');
  // A paragraph in a cell does not end the row.
  for (const block of page.querySelectorAll('p, tr, li')) if (!block.parentElement?.closest('td')) block.append('\n');
  return (page.body.textContent ?? '').trimEnd();
}

/** An RTF document with its formats, or as plain text that can be searched. */
export function RichText({ data, fileName, format, onReady, onFail }: RendererProps) {
  const [html, setHtml] = useState<string | null>(null);
  const [plain, setPlain] = useState(false);
  const ready = useLatest(onReady);
  const fail = useLatest(onFail);

  useEffect(() => {
    let current = true;
    // The worker gets a copy: the bytes are still needed, for saving the file.
    readRichText(data.slice(0)).then(
      (page) => {
        if (!current) return;
        setHtml(page);
        ready.current({ pageCount: 1, version: 'RTF' });
      },
      (cause: unknown) => {
        if (current) fail.current({ code: 'PARSE_FAILED', message: cause instanceof Error ? cause.message : 'This document could not be read.', format, cause });
      },
    );
    return () => {
      current = false;
    };
  }, [data, format, ready, fail]);

  const text = useMemo(() => (plain && html !== null ? pageText(html) : ''), [plain, html]);
  const toggle = (
    <ToolButton
      label={plain ? 'Show formatted document' : 'Show as plain text'}
      active={plain}
      onClick={() => setPlain((was) => !was)}
    >
      <CodeIcon />
    </ToolButton>
  );
  const viewer = useTextViewer(text, { defaultWrap: true, extraTools: toggle });
  usePublishControls(plain ? viewer.controls : { tools: toggle });

  if (html === null) return <LoadingPanel label="Reading document…" />;
  return plain ? viewer.element : <SafeFrame html={PAGE_STYLE + html} title={fileName} allowRemote={false} />;
}
