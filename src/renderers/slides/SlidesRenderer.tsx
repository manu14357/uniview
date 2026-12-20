import { useCallback, useEffect, useState } from 'react';
import { useLatest } from '../../core/hooks';
import type { RendererProps } from '../../core/types';
import { LoadingPanel } from '../../ui/Panels';
import { PagedView } from '../pages/PagedView';
import { EngineError } from '../shared/engineHost';
import { PasswordForm } from '../shared/PasswordForm';
import { takeSlidesRead } from './preload';
import { openSlides, type SlidesFile } from './slidesClient';

const NO_SLIDES: never[] = [];

export default function SlidesRenderer({ data, format, initialPage, onReady, onFail }: RendererProps) {
  const [file, setFile] = useState<SlidesFile | null>(null);
  const [password, setPassword] = useState<string | null>(null);
  const [prompt, setPrompt] = useState<'ask' | 'wrong' | null>(null);
  const callbacks = useLatest({ format, onReady, onFail });

  useEffect(() => {
    let closed = false;
    const opening = (password === null && takeSlidesRead(data)) || openSlides(data, password ?? undefined);
    opening.file.then(
      (opened) => {
        if (closed) return;
        setPrompt(null);
        setFile(opened);
      },
      (error: unknown) => {
        if (closed) return;
        if (error instanceof EngineError && error.code === 'password') {
          setPrompt(password === null ? 'ask' : 'wrong');
          return;
        }
        callbacks.current.onFail({
          code: 'PARSE_FAILED',
          message: error instanceof Error ? error.message : 'This presentation could not be opened.',
          format: callbacks.current.format,
          cause: error,
        });
      },
    );
    return () => {
      closed = true;
      opening.drop();
      setFile(null);
    };
  }, [data, password, callbacks]);

  const onShown = useCallback(() => {
    if (file) callbacks.current.onReady({ pageCount: file.pages.length, title: file.title, author: file.author });
  }, [file, callbacks]);

  return (
    <PagedView
      source={file}
      pages={file?.pages ?? NO_SLIDES}
      initialPage={initialPage}
      label="Presentation"
      noun="Slide"
      onShown={onShown}
    >
      {prompt ? (
        <PasswordForm title="This presentation is password protected" wrong={prompt === 'wrong'} onSubmit={setPassword} />
      ) : (
        <LoadingPanel label="Opening presentation…" />
      )}
    </PagedView>
  );
}
