import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ComponentType,
  type KeyboardEvent,
} from 'react';
import { ControlsContext, createControlsStore } from './controls';
import { setDraggedFile } from './dragging';
import { detectFormat, expectedFormat, formatFamily, formatNamed, unsupportedReason } from './formats';
import { useIsNarrow, useLatest, useResolvedTheme } from './hooks';
import { largeBlob, MOST_BYTES, TooLargeError } from './largeFile';
import { FetchError, loadSource, nameFromUrl, type LoadedSource } from './loadSource';
import type { DocumentInfo, FormatFamily, RendererProps, SupportedFormat, UniViewProps, ViewerError } from './types';
import { isZip } from '../preview/archive';
import { previewModel, type ModelPreview } from '../preview/readPreview';
import { ErrorPanel, LoadingPanel, RendererBoundary } from '../ui/Panels';
import { createLoadClock } from '../ui/LoadTime';
import { SavedPicture } from '../ui/SavedPicture';
import { Toolbar } from '../ui/Toolbar';
import { dropCadRead, keepCadRead, startCadRead, type CadRead } from '../renderers/cad/cadClient';
import type { CadKind } from '../renderers/cad/protocol';
import { preloadCad } from '../renderers/cad/preload';
import { dropEmailRead, preloadEmail, startEmailRead } from '../renderers/email/preload';
import { dropImageRead, preloadImage, startImageRead } from '../renderers/image/preload';
import { keepModelRead, preloadModel, startModelRead } from '../renderers/model/shared/preload';
import { recallPart } from '../renderers/model/shared/recall';
import { pixelRatio } from '../renderers/pages/layout';
import type { ViewSize } from '../renderers/pages/types';
import { dropPdfRead, preloadPdf, startPdfRead } from '../renderers/pdf/preload';
import { preloadSheet } from '../renderers/sheet/preload';
import { dropSheetRead, startSheetRead } from '../renderers/sheet/sheetClient';
import { dropWordRead, preloadWord, startWordRead } from '../renderers/word/preload';
import { dropSlidesRead, preloadSlides, startSlidesRead } from '../renderers/slides/preload';
import { downloadBlob } from '../utils/download';

type Renderer = ComponentType<RendererProps>;

const RENDERERS: Record<FormatFamily, () => Promise<{ default: Renderer }>> = {
  cad: () => import('../renderers/cad/CadRenderer'),
  model: () => import('../renderers/model/shared/ModelRenderer'),
  pdf: () => import('../renderers/pdf/PdfRenderer'),
  word: () => import('../renderers/word/WordRenderer'),
  slides: () => import('../renderers/slides/SlidesRenderer'),
  spreadsheet: () => import('../renderers/sheet/SheetRenderer'),
  image: () => import('../renderers/image/ImageRenderer'),
  email: () => import('../renderers/email/EmailRenderer'),
  html: () => import('../renderers/text/HtmlRenderer'),
  text: () => import('../renderers/text/TextRenderer'),
};

/** Load a family's engine together with its viewer. */
const PRELOADS: Partial<Record<FormatFamily, (format: SupportedFormat) => Promise<unknown>>> = {
  cad: (format) => preloadCad(format as CadKind),
  model: preloadModel,
  email: preloadEmail,
  image: preloadImage,
  pdf: preloadPdf,
  spreadsheet: preloadSheet,
  word: preloadWord,
  slides: preloadSlides,
  text: (format) => Promise.all([RENDERERS.text(), format === 'rtf' && preloadWord()]),
};

/** Families whose worker reads the file while the page sets up the viewer. */
interface Read {
  start: (data: ArrayBuffer, format: SupportedFormat, firstPage: number, view: ViewSize) => void;
  drop: (data: ArrayBuffer) => void;
}
const READS: Partial<Record<FormatFamily, Read>> = {
  email: { start: startEmailRead, drop: dropEmailRead },
  image: { start: startImageRead, drop: dropImageRead },
  pdf: { start: startPdfRead, drop: dropPdfRead },
  spreadsheet: { start: startSheetRead, drop: dropSheetRead },
  word: { start: startWordRead, drop: dropWordRead },
  slides: { start: startSlidesRead, drop: dropSlidesRead },
};

/**
 * Start loading what the file probably needs while the file itself loads.
 * Failures are ignored here: they show up again when the renderer is used.
 */
function preloadRenderer(format: SupportedFormat | null) {
  if (!format) return;
  const family = formatFamily(format);
  const load: (format: SupportedFormat) => Promise<unknown> = PRELOADS[family] ?? RENDERERS[family];
  load(format).catch(() => undefined);
}

/**
 * Drawings up to this size are read while the page still closes the previous
 * one. Two large drawings at a time would take too much memory.
 */
const SMALL_DRAWING = 8 * 1024 * 1024;

/** Let the CAD worker read a picked drawing before the page has loaded it. */
function startPickedDrawing(file: unknown, format: SupportedFormat | null): CadRead | null {
  if (!(file instanceof Blob) || file.size > SMALL_DRAWING || !format) return null;
  return formatFamily(format) === 'cad' ? startCadRead(file, format as CadKind) : null;
}

type State =
  | { phase: 'idle' }
  | { phase: 'loading'; progress?: number }
  | {
      phase: 'preview';
      preview: ModelPreview;
      /** The file holds no picture: one is being drawn, or was, unless that takes too much to read. */
      drawing?: 'under way' | 'done' | 'too large';
      startedAt: number;
      loadId: number;
    }
  | {
      phase: 'ready';
      source: LoadedSource;
      format: SupportedFormat;
      Renderer: Renderer;
      startedAt: number;
      loadId: number;
      /** Bytes of the file. */
      size: number;
    }
  | { phase: 'error'; error: ViewerError; source?: LoadedSource };

function toViewerError(cause: unknown, format?: SupportedFormat): ViewerError {
  if (cause instanceof FetchError) {
    return { code: 'FETCH_FAILED', message: cause.message, cause };
  }
  return {
    code: 'PARSE_FAILED',
    message: cause instanceof Error ? cause.message : 'The file could not be read.',
    format,
    cause,
  };
}

/** So much is read to draw a picture, which is no more than opening the model takes. Larger ones need a lot of memory. */
const LARGEST_DRAWN = 1e9;
/** From a server that cannot send parts of a file, so much is downloaded to find the picture in it. */
const MOST_SEARCHED = 25e6;

/** Families that show an empty file as what it is. The others have nothing to show. */
const MAY_BE_EMPTY = new Set<FormatFamily>(['text', 'html']);
/** Web pages larger than this are shown as their source. */
const LARGEST_PAGE = 256 * 1024 * 1024;

/** Names of all files in a document but films and sounds. */
const NO_MEDIA = /^(?!.*\.(mp4|m4v|mov|avi|wmv|asf|mpe?g|mkv|webm|mp3|m4a|wav|wma|aac|aiff?)$)/i;

/** The viewer that reads a large file in pieces, if one does. */
function largeFamily(format: SupportedFormat, size: number): FormatFamily | null {
  const family = formatFamily(format);
  if (family === 'html') return size > LARGEST_PAGE ? 'text' : null;
  if (format === 'csv' || format === 'tsv') return size > MOST_BYTES ? 'text' : family;
  if (format === 'tiff') return family;
  return family === 'model' || (family === 'text' && format !== 'rtf') ? family : null;
}

function isEditable(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return target.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName);
}

/**
 * Displays a document, spreadsheet, image or CAD drawing. The format is
 * detected automatically; each family's renderer is loaded on demand.
 */
export function UniView({
  file,
  format: wantedFormat,
  fileName,
  theme = 'light',
  toolbar = true,
  allowDownload = true,
  allowReport = true,
  allowMeasure = true,
  allowDrag = false,
  previewImg = false,
  previewLimit,
  initialPage = 1,
  onLoad,
  onError,
  onPageChange,
  onZoomChange,
  resolveFile,
  className,
  style,
}: UniViewProps) {
  const resolvedTheme = useResolvedTheme(theme);
  // JavaScript can pass any word here. One that names no format is left out.
  const explicitFormat = (wantedFormat && formatNamed(wantedFormat)) || undefined;
  const [state, setState] = useState<State>({ phase: file ? 'loading' : 'idle' });
  /** Counts up to open the file again. */
  const [attempt, setAttempt] = useState(0);
  /** Which file is opened in full although `previewImg` asks for its picture. */
  const [opened, setOpened] = useState<{ file: typeof file; picture: ModelPreview['picture'] }>();
  if (opened && (opened.file !== file || !previewImg)) setOpened(undefined);
  const wantsPicture = previewImg && !opened;
  const [fullscreen, setFullscreen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const bodyRef = useRef<HTMLDivElement>(null);
  const store = useMemo(createControlsStore, []);
  const clock = useMemo(createLoadClock, []);
  const callbacks = useLatest({ onLoad, onError, onPageChange, onZoomChange });
  const loadCounter = useRef(0);
  /** What the host was told of a load already. React runs effects twice in strict mode. */
  const told = useRef({ loadId: 0, ready: false, failed: false });
  const firstPage = useLatest(initialPage);
  const themeRef = useLatest(resolvedTheme);
  const resolver = useLatest(resolveFile);

  const fail = useCallback(
    (error: ViewerError, source?: LoadedSource) => {
      setState({ phase: 'error', error, source });
      clock.set(null);
      callbacks.current.onError?.(error);
    },
    [callbacks, clock],
  );

  // Load the source whenever it changes.
  useEffect(() => {
    if (!file) {
      setState({ phase: 'idle' });
      clock.set(null);
      return;
    }
    const controller = new AbortController();
    const startedAt = performance.now();
    const showLoading = () => {
      setState({ phase: 'loading' });
      clock.set({ startedAt });
    };
    const expected = explicitFormat ?? expectedFormat(file, fileName);
    const mayBeModel = !expected || formatFamily(expected) === 'model';
    if (wantsPicture && mayBeModel) {
      // Most pictures are there sooner than this takes to be drawn.
      const slow = setTimeout(showLoading, 100);
      const most = previewLimit ?? LARGEST_DRAWN;
      previewModel(file, { fileName, explicit: explicitFormat, most: previewLimit ?? MOST_SEARCHED, signal: controller.signal })
        .then((preview) => {
          if (controller.signal.aborted) return;
          if (!preview) {
            setOpened({ file, picture: null }); // not a 3D model
            return;
          }
          const shown = { phase: 'preview', preview, startedAt, loadId: ++loadCounter.current } as const;
          if (preview.picture || typeof Worker === 'undefined') {
            setState(shown);
            return;
          }
          setState({ ...shown, drawing: 'under way' });
          clock.set({ startedAt });
          const { signal } = controller;
          import('../preview/drawnPicture')
            .then(({ drawPicture }) => drawPicture(file, preview, {
                fileName,
                explicit: explicitFormat,
                theme: themeRef.current,
                resolveFile: resolver.current,
                most,
                signal,
              }),
            )
            .catch(() => null) // opening the model tells what is wrong with it
            .then((picture) => {
              if (signal.aborted) picture?.image.close();
              else setState({ ...shown, preview: { ...preview, picture }, drawing: preview.size > most ? 'too large' : 'done' });
            });
        })
        .catch((cause) => {
          if (!controller.signal.aborted) fail(toViewerError(cause));
        })
        .finally(() => clearTimeout(slow));
      return () => {
        clearTimeout(slow);
        controller.abort();
      };
    }
    showLoading();
    let drawing = startPickedDrawing(file, expected);
    let dropRead: (() => void) | undefined;
    preloadRenderer(expected);
    // A 3D model that was opened before needs neither the file nor an engine.
    const recall = recallPart(fileName, explicitFormat);
    loadSource(file, {
      fileName,
      signal: controller.signal,
      isKnown: mayBeModel ? recall.isKnown : undefined,
      // Only a slow download is worth a progress bar; each one costs a render.
      onProgress: (progress) => {
        if (performance.now() - startedAt > 150) setState({ phase: 'loading', progress });
      },
    })
      .then(async (source) => {
        if (controller.signal.aborted) return;
        const known = recall.found;
        let format = known?.format ?? detectFormat({ ...source, explicit: explicitFormat });
        if (source.large && !(format && largeFamily(format, source.large.size))) {
          const { large } = source;
          // Films and sounds are most of a large presentation, and not played.
          const needs = isZip(new Uint8Array(source.data)) ? NO_MEDIA : undefined;
          const { neededBlock } = await import('./needed');
          const onProgress = (progress: number) => setState({ phase: 'loading', progress });
          const block = neededBlock(large, needs, onProgress).then((piece) => (piece instanceof Blob ? large.whole(onProgress) : piece));
          const data = await block.catch((cause: unknown) => {
            if (!(cause instanceof TooLargeError)) throw cause;
            fail({ code: 'PARSE_FAILED', message: cause.message, format: format ?? undefined, cause }, source);
          });
          if (!data) return;
          if (controller.signal.aborted) return;
          source = { ...source, data, large: undefined, original: data.byteLength < large.size ? large : undefined };
          format = detectFormat({ ...source, explicit: explicitFormat });
        }
        if (source.large && !source.large.blob && format === 'tiff') {
          // Its engine takes what it shows from a file that the browser keeps.
          const blob = await source.large.toBlob((progress) => setState({ phase: 'loading', progress }));
          if (controller.signal.aborted) return;
          source = { ...source, large: await largeBlob(blob, controller.signal) };
        }
        const size = known?.fileSize ?? (source.large ?? source.original)?.size ?? source.data.byteLength;
        if (!size && !(format && MAY_BE_EMPTY.has(formatFamily(format)))) {
          fail({ code: 'PARSE_FAILED', message: 'This file is empty.', format: format ?? undefined }, source);
          return;
        }
        if (!format) {
          const reason = unsupportedReason(source.name);
          const message = `"${source.name}" is not of a kind that can be shown here. Its name may have the wrong ending, or none.`;
          fail(reason ? { code: 'UNSUPPORTED_FORMAT', message: reason } : { code: 'UNKNOWN_FORMAT', message }, source);
          return;
        }
        // The worker reads while the viewer is set up and shown.
        const read = READS[formatFamily(format)];
        const { clientWidth: width = 0, clientHeight: height = 0 } = bodyRef.current ?? {};
        if (!source.large) read?.start(source.data, format, firstPage.current, { width, height, dpr: pixelRatio() });
        dropRead = () => read?.drop(source.data);
        if (known) keepModelRead(source.data, known.scene);
        else if (formatFamily(format) === 'model') {
          startModelRead(format, source.name, source.data, source.large, controller.signal)?.then(
            ({ scene, readMs }) =>
              recall.remember(source.identity, { format, fileSize: size, scene }, readMs, typeof file === 'string'),
            () => undefined, // reported by the viewer
          );
        }
        if (formatFamily(format) === 'cad') {
          drawing ??= startCadRead(source.data.slice(0), format as CadKind);
        } else if (drawing) {
          dropCadRead(drawing); // the name said drawing, the content does not
          drawing = null;
        }
        // Awaited here rather than with Suspense, which holds back content that
        // arrives soon after its fallback was shown.
        try {
          const family = (source.large && largeFamily(format, source.large.size)) || formatFamily(format);
          const { default: Renderer } = await RENDERERS[family]();
          if (controller.signal.aborted) return;
          if (drawing) keepCadRead(source.data, drawing);
          setState({ phase: 'ready', source, format, Renderer, startedAt, loadId: ++loadCounter.current, size });
        } catch (cause) {
          if (controller.signal.aborted) return;
          const message = cause instanceof Error ? cause.message : 'The viewer could not be loaded.';
          fail({ code: 'RENDER_FAILED', message, format, cause }, source);
        }
      })
      .catch((cause) => {
        if (controller.signal.aborted) return;
        fail(toViewerError(cause));
      });
    return () => {
      controller.abort();
      if (drawing) dropCadRead(drawing); // also when the viewer has it, which is about to go
      dropRead?.(); // nothing to drop once the viewer took it
    };
  }, [file, fileName, explicitFormat, wantsPicture, previewLimit, attempt, fail, firstPage, themeRef, resolver, clock]);

  // Report page and zoom changes published by the active renderer.
  useEffect(() => {
    let page: number | undefined;
    let zoom: number | undefined;
    return store.subscribe(() => {
      const controls = store.get();
      if (controls.page !== undefined && controls.page !== page) {
        page = controls.page;
        callbacks.current.onPageChange?.(page);
      }
      if (controls.zoom !== undefined && controls.zoom !== zoom) {
        zoom = controls.zoom;
        callbacks.current.onZoomChange?.(zoom);
      }
    });
  }, [store, callbacks]);

  useEffect(() => {
    const update = () => setFullscreen(document.fullscreenElement === rootRef.current);
    document.addEventListener('fullscreenchange', update);
    return () => document.removeEventListener('fullscreenchange', update);
  }, []);

  const source = state.phase === 'ready' || state.phase === 'error' ? state.source : undefined;
  const preview = state.phase === 'preview' ? state.preview : undefined;
  const isRemembered = state.phase === 'ready' && state.size > 0 && state.source.data.byteLength === 0;
  const download = useCallback(() => {
    const name = source?.name ?? preview?.name;
    if (!name) return;
    const save = async ({ data, large, original = large, mime }: LoadedSource) =>
      downloadBlob(new Blob([original ? await original.toBlob() : data], { type: mime ?? undefined }), name);
    if (source && ((!isRemembered && !source.large && !source.original) || !file)) {
      void save(source);
      return;
    }
    if (!file) return;
    // The model was shown without its file, or without keeping it: get it now.
    loadSource(file, { fileName, signal: new AbortController().signal }).then(save, (cause) =>
      callbacks.current.onError?.(toViewerError(cause)),
    );
  }, [source, preview, isRemembered, file, fileName, callbacks]);

  const toggleFullscreen = useCallback(() => {
    const root = rootRef.current;
    if (!root) return;
    if (document.fullscreenElement) void document.exitFullscreen();
    else void root.requestFullscreen?.().catch(() => undefined);
  }, []);

  const onKeyDown = useCallback(
    (event: KeyboardEvent<HTMLDivElement>) => {
      // A viewer inside this one, such as an attachment of a mail, has keys of its own.
      if (event.target instanceof Element && event.target.closest('.uv-root') !== event.currentTarget) return;
      if (isEditable(event.target) || event.altKey || event.ctrlKey || event.metaKey) return;
      const c = store.get();
      const actions: Record<string, (() => void) | undefined> = {
        '+': c.zoomIn,
        '=': c.zoomIn,
        '-': c.zoomOut,
        '0': c.fit,
        PageDown: c.goToPage && c.page && c.pageCount && c.page < c.pageCount ? () => c.goToPage!(c.page! + 1) : undefined,
        PageUp: c.goToPage && c.page && c.page > 1 ? () => c.goToPage!(c.page! - 1) : undefined,
      };
      const action = actions[event.key];
      if (action) {
        event.preventDefault();
        action();
      }
    },
    [store],
  );

  const ready = state.phase === 'ready' ? state : null;
  const loadId = state.phase === 'ready' || state.phase === 'preview' ? state.loadId : undefined;
  if (loadId && told.current.loadId !== loadId) told.current = { loadId, ready: false, failed: false };
  const onReady = useCallback(
    (info: Omit<DocumentInfo, 'fileName' | 'fileSize' | 'format'>) => {
      const { loadId, ready: isKnown, failed } = told.current;
      if (!ready || loadId !== ready.loadId || isKnown || failed) return;
      told.current.ready = true;
      const shownAt = performance.now();
      clock.set({ startedAt: ready.startedAt, shownAt });
      callbacks.current.onLoad?.({
        ...info,
        format: ready.format,
        fileName: ready.source.name,
        fileSize: ready.source.large?.size ?? ready.size,
        loadTimeMs: Math.round(shownAt - ready.startedAt),
      });
    },
    [ready, callbacks, clock],
  );
  const onPreviewShown = useCallback(() => {
    if (state.phase !== 'preview' || state.drawing === 'under way' || told.current.loadId !== state.loadId || told.current.ready) return;
    told.current.ready = true;
    const { preview, drawing, startedAt } = state;
    const shownAt = performance.now();
    clock.set({ startedAt, shownAt });
    callbacks.current.onLoad?.({
      format: preview.format,
      fileName: preview.name,
      fileSize: preview.size,
      pageCount: 1,
      preview: !preview.picture ? 'none' : drawing ? 'drawn' : 'picture',
      loadTimeMs: Math.round(shownAt - startedAt),
    });
  }, [state, callbacks, clock]);
  const onFail = useCallback(
    (error: ViewerError) => {
      if (!ready || told.current.loadId !== ready.loadId || told.current.failed) return;
      told.current.failed = true;
      fail(error, ready.source);
    },
    [fail, ready],
  );

  const displayName = source?.name ?? preview?.name ?? fileName ?? (typeof file === 'string' && file ? nameFromUrl(file) : '');
  const problem = (error: ViewerError, of?: LoadedSource) => {
    const size = of && (of.large?.size ?? (state.phase === 'ready' ? state.size : of.data.byteLength));
    return (
      <ErrorPanel
        error={error}
        file={{ name: of?.name ?? displayName, size }}
        onRetry={() => setAttempt((n) => n + 1)}
        onDownload={allowDownload && of && size ? download : undefined}
        canReport={allowReport}
      />
    );
  };

  let body;
  if (state.phase === 'idle') {
    body = <div className="uv-panel uv-muted">No file selected</div>;
  } else if (state.phase === 'loading') {
    const panel = <LoadingPanel label="Opening file…" progress={state.progress} />;
    body = opened?.picture ? (
      <>
        <SavedPicture picture={opened.picture} hasToolbar={toolbar} />
        <div className="uv-overlay">{panel}</div>
      </>
    ) : (
      panel
    );
  } else if (state.phase === 'preview') {
    const { picture, format } = state.preview;
    body = (
      <SavedPicture
        picture={picture}
        isDrawing={state.drawing === 'under way'}
        isTooLarge={state.drawing === 'too large'}
        hasToolbar={toolbar}
        onShown={onPreviewShown}
        onOpen={() => setOpened({ file, picture })}
        onIntent={() => preloadRenderer(format)}
      />
    );
  } else if (state.phase === 'error') {
    body = problem(state.error, state.source);
  } else {
    const { Renderer } = state;
    body = (
      <RendererBoundary
        key={state.loadId}
        onError={onFail}
        fallback={(error) => problem(error, state.source)}
      >
        <Renderer
          data={state.source.data}
          large={state.source.large}
          fileName={state.source.name}
          format={state.format}
          theme={resolvedTheme}
          initialPage={initialPage}
          onReady={onReady}
          onFail={onFail}
          resolveFile={resolveFile}
          allowMeasure={allowMeasure}
        />
      </RendererBoundary>
    );
  }

  const narrow = useIsNarrow(rootRef, 640);
  return (
    <ControlsContext.Provider value={store}>
      <div
        ref={rootRef}
        className={`uv-root${className ? ` ${className}` : ''}`}
        data-theme={resolvedTheme}
        data-narrow={narrow || undefined}
        style={style}
        onKeyDown={onKeyDown}
        role="region"
        aria-label={displayName ? `Viewer: ${displayName}` : 'File viewer'}
      >
        {toolbar && state.phase !== 'idle' && (
          <Toolbar
            store={store}
            clock={clock}
            fileName={displayName}
            formatLabel={(ready?.format ?? preview?.format ?? '').toUpperCase()}
            onDragFile={allowDrag && file ? (data) => setDraggedFile(data, file, displayName || undefined) : undefined}
            onDownload={allowDownload && (source || preview) ? download : undefined}
            onFullscreen={toggleFullscreen}
            fullscreen={fullscreen}
          />
        )}
        <div ref={bodyRef} className="uv-body">{body}</div>
      </div>
    </ControlsContext.Provider>
  );
}

export default UniView;
