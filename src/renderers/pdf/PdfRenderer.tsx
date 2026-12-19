import { useCallback, useEffect, useState, type FormEvent } from 'react';
import { useLatest } from '../../core/hooks';
import type { RendererProps } from '../../core/types';
import { LoadingPanel } from '../../ui/Panels';
import { PagedView } from '../pages/PagedView';
import { EngineError } from '../shared/engineHost';
import { PdfFile } from './pdfClient';
import { takePdfRead } from './preload';

const NO_PAGES: never[] = [];

export default function PdfRenderer({ data, initialPage, onReady, onFail }: RendererProps) {
  const [file, setFile] = useState<PdfFile | null>(null);
  const [password, setPassword] = useState<string | null>(null);
  const [prompt, setPrompt] = useState<'ask' | 'wrong' | null>(null);
  const callbacks = useLatest({ onReady, onFail });

  useEffect(() => {
    const controller = new AbortController();
    let mine: PdfFile | null = null;
    const opening = (password === null && takePdfRead(data)) || PdfFile.open(data, password ?? '');
    opening.then(
      (opened) => {
        if (controller.signal.aborted) return opened.close();
        mine = opened;
        setPrompt(null);
        setFile(opened);
      },
      (error: unknown) => {
        if (controller.signal.aborted) return;
        if (error instanceof EngineError && error.code === 'password') {
          setPrompt(password === null ? 'ask' : 'wrong');
          return;
        }
        callbacks.current.onFail({
          code: 'PARSE_FAILED',
          message: error instanceof Error ? error.message : 'This PDF could not be opened.',
          format: 'pdf',
          cause: error,
        });
      },
    );
    return () => {
      controller.abort();
      mine?.close();
      setFile(null);
    };
  }, [data, password, callbacks]);

  const onShown = useCallback(() => {
    if (file) callbacks.current.onReady({ pageCount: file.pages.length, title: file.title, author: file.author });
  }, [file, callbacks]);

  return (
    <PagedView source={file} pages={file?.pages ?? NO_PAGES} initialPage={initialPage} label="PDF document" onShown={onShown}>
      {prompt ? <PasswordForm wrong={prompt === 'wrong'} onSubmit={setPassword} /> : <LoadingPanel label="Opening PDF…" />}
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
        <label className="uv-panel-title" htmlFor="uv-pdf-password">
          This PDF is password protected
        </label>
        {wrong && (
          <div className="uv-error-text" id="uv-pdf-password-wrong" role="alert">
            That password is not correct. Try again.
          </div>
        )}
        <input
          id="uv-pdf-password"
          name="password"
          type="password"
          autoComplete="off"
          autoFocus
          required
          placeholder="Password"
          aria-invalid={wrong}
          aria-describedby={wrong ? 'uv-pdf-password-wrong' : undefined}
        />
        <button type="submit" className="uv-button">
          Open
        </button>
      </form>
    </div>
  );
}
