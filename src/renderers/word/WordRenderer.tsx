import { useCallback, useEffect, useState, useSyncExternalStore } from 'react';
import { useLatest } from '../../core/hooks';
import type { RendererProps } from '../../core/types';
import { LoadingPanel } from '../../ui/Panels';
import { PagedView } from '../pages/PagedView';
import { EngineError } from '../shared/engineHost';
import { PasswordForm } from '../shared/PasswordForm';
import { takeWordRead } from './preload';
import { WordFile, type KnownPages } from './wordClient';

const NOTHING: KnownPages = { pages: [], complete: true };
const getNothing = () => NOTHING;
const subscribeToNothing = () => () => undefined;

export default function WordRenderer({ data, format, initialPage, onReady, onFail }: RendererProps) {
  const [file, setFile] = useState<WordFile | null>(null);
  const [password, setPassword] = useState<string | null>(null);
  const [prompt, setPrompt] = useState<'ask' | 'wrong' | null>(null);
  const callbacks = useLatest({ onReady, onFail });
  const { pages, complete } = useSyncExternalStore(
    file?.subscribe ?? subscribeToNothing,
    file?.getKnown ?? getNothing,
    getNothing,
  );

  useEffect(() => {
    let closed = false;
    let mine: WordFile | null = null;
    const opening = (password === null && takeWordRead(data)) || WordFile.open(data, password ?? undefined);
    opening.then(
      (opened) => {
        if (closed) return opened.close();
        mine = opened;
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
          message: error instanceof Error ? error.message : 'This document could not be opened.',
          format,
          cause: error,
        });
      },
    );
    return () => {
      closed = true;
      mine?.close();
      setFile(null);
    };
  }, [data, format, password, callbacks]);

  const onShown = useCallback(() => {
    if (!file) return;
    const { title, author, known } = file;
    callbacks.current.onReady({
      // Of a long document that is not laid out yet, what Word counted.
      pageCount: known.complete ? known.pages.length : Math.max(known.pages.length, file.savedPages),
      title: title || undefined,
      author: author || undefined,
    });
  }, [file, callbacks]);

  return (
    <PagedView
      source={file}
      pages={pages}
      complete={complete}
      initialPage={initialPage}
      label="Word document"
      onShown={onShown}
    >
      {prompt ? (
        <PasswordForm
          title="This document is password protected"
          wrong={prompt === 'wrong'}
          onSubmit={setPassword}
        />
      ) : (
        <LoadingPanel label="Opening document…" />
      )}
    </PagedView>
  );
}
