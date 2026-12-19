import { useCallback, useEffect, useState, useSyncExternalStore, type FormEvent } from 'react';
import { useLatest } from '../../core/hooks';
import type { RendererProps } from '../../core/types';
import { LoadingPanel } from '../../ui/Panels';
import { PagedView } from '../pages/PagedView';
import { EngineError } from '../shared/engineHost';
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
        <PasswordForm wrong={prompt === 'wrong'} onSubmit={setPassword} />
      ) : (
        <LoadingPanel label="Opening document…" />
      )}
    </PagedView>
  );
}

function PasswordForm({ wrong, onSubmit }: { wrong: boolean; onSubmit: (password: string) => void }) {
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const value = new FormData(event.currentTarget).get('password');
    if (typeof value === 'string') onSubmit(value);
  };
  return (
    <div className="uv-panel">
      <form className="uv-password" onSubmit={submit}>
        <label className="uv-panel-title" htmlFor="uv-word-password">
          This document is password protected
        </label>
        {wrong && (
          <div className="uv-error-text" id="uv-word-password-wrong" role="alert">
            That password is not correct. Try again.
          </div>
        )}
        <input
          id="uv-word-password"
          name="password"
          type="password"
          autoComplete="off"
          autoFocus
          required
          placeholder="Password"
          aria-invalid={wrong}
          aria-describedby={wrong ? 'uv-word-password-wrong' : undefined}
        />
        <button type="submit" className="uv-button">
          Open
        </button>
      </form>
    </div>
  );
}
