import { useCallback, useEffect, useRef, useState, type CSSProperties, type DragEvent, type FormEvent } from 'react';
import { ACCEPTED_EXTENSIONS, FILE_PICKER_TYPES, formatFamily, preloadCad, preloadEmail, preloadImage, preloadModel, preloadPdf, preloadSheet, preloadSlides, preloadWord, setFileHandle, UniView, type DocumentInfo, type FileSource, type ThemeMode, type ViewerError } from '../src';
import { droppedFiles, fileSet, type FileSet } from './files';
import { GROUPS, LOGOS, logoUrl, SAMPLES, sampleUrl, type Sample } from './samples';

const extension = (file: string) => file.slice(file.lastIndexOf('.') + 1);

const savesData = () =>
  (navigator as Navigator & { connection?: { saveData?: boolean } }).connection?.saveData ?? false;

/** Gets ready for the formats people open most, one after the other. */
async function prepareFormats() {
  for (const prepare of [preloadPdf, preloadWord, preloadSheet, preloadSlides, preloadEmail]) await prepare();
  await preloadImage('tiff');
  await preloadModel();
  for (const format of ['prt', 'ipt', 'sldprt']) await preloadModel(format);
  await preloadCad();
  for (const format of ['catpart', 'jt', 'glb']) await preloadModel(format);
}

/**
 * A part of the assembly `from`, read by the dev server on this computer from
 * the path the assembly stores or next to the assembly (see
 * scripts/vite-local-files.ts). The published demo has no server.
 */
async function localPart(path: string, from: FileSource, name?: string): Promise<Blob | null> {
  if (!import.meta.env.DEV || !path) return null;
  const assembly = name ?? (from instanceof File ? from.name : '');
  const query = new URLSearchParams({ path, from: assembly, size: from instanceof Blob ? String(from.size) : '' });
  const response = await fetch(`/@uniview/local-file?${query}`).catch(() => null);
  return response?.ok ? response.blob() : null;
}

/** 3D samples fetched ahead of a click, by file name. */
const fetched = new Map<string, ArrayBuffer>();

/** The pointer is on a 3D sample: fetch it and its engine, so that a click shows it at once. */
function prepareSample({ file, group }: Sample) {
  if (group !== '3D CAD' || savesData() || fetched.has(file)) return;
  preloadModel(extension(file)).catch(() => undefined);
  fetch(sampleUrl(file))
    .then((response) => (response.ok ? response.arrayBuffer() : undefined))
    .then((bytes) => bytes && fetched.set(file, bytes))
    .catch(() => undefined);
}

/** A sample's bytes if they are here already (UniView reads a copy), else its address. */
const sampleSource = (file: string) => fetched.get(file) ?? sampleUrl(file);

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

function initialTheme(): ThemeMode {
  const saved = localStorage.getItem('uniview-demo-theme');
  return saved === 'light' || saved === 'dark' || saved === 'auto' ? saved : 'auto';
}

function useDarkPreference(theme: ThemeMode) {
  const [systemDark, setSystemDark] = useState(() => window.matchMedia('(prefers-color-scheme: dark)').matches);
  useEffect(() => {
    const media = window.matchMedia('(prefers-color-scheme: dark)');
    const update = () => setSystemDark(media.matches);
    media.addEventListener('change', update);
    return () => media.removeEventListener('change', update);
  }, []);
  return theme === 'dark' || (theme === 'auto' && systemDark);
}

/** The maker's logo of a sample's format, or else its extension. */
function Badge({ sample }: { sample: Sample }) {
  const ext = extension(sample.file);
  if (sample.logo) {
    const { name, color } = LOGOS[sample.logo];
    return (
      <span className="sample-ext sample-logo" title={`${name} · .${ext}`}>
        <span className="logo" role="img" aria-label={name} style={{ '--logo': `url(${logoUrl(sample.logo)})`, '--brand': color } as CSSProperties} />
      </span>
    );
  }
  return (
    <span className="sample-ext" data-group={sample.group === '3D CAD' ? '3d' : undefined} data-long={ext.length > 5 || undefined}>
      {ext}
    </span>
  );
}

export default function App() {
  const [source, setSource] = useState<{ file: FileSource; name?: string; sample?: string; parts?: FileSet['byName'] } | null>(null);
  const [theme, setTheme] = useState<ThemeMode>(initialTheme);
  const [info, setInfo] = useState<DocumentInfo | null>(null);
  const [error, setError] = useState<ViewerError | null>(null);
  const [url, setUrl] = useState('');
  const [dragging, setDragging] = useState(false);
  const [previewImg, setPreviewImg] = useState(() => new URLSearchParams(window.location.search).get('preview_img') === 'true');
  const [menuOpen, setMenuOpen] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);
  const dark = useDarkPreference(theme);

  useEffect(() => {
    localStorage.setItem('uniview-demo-theme', theme);
    document.documentElement.dataset.theme = dark ? 'dark' : 'light';
  }, [theme, dark]);

  const open = useCallback((file: FileSource, name?: string, sample?: string, parts?: FileSet['byName']) => {
    setSource({ file, name, sample, parts });
    setInfo(null);
    setError(null);
    setMenuOpen(false);
  }, []);

  const openAll = useCallback(
    (files: File[]) => {
      const set = fileSet(files);
      if (set) open(set.main, undefined, undefined, set.byName);
    },
    [open],
  );

  // Get ready for a visitor's first file once the page is idle.
  useEffect(() => {
    if (savesData()) return;
    const prepare = () => void prepareFormats().catch(() => undefined);
    if (!window.requestIdleCallback) {
      const timer = setTimeout(prepare, 500);
      return () => clearTimeout(timer);
    }
    const idle = window.requestIdleCallback(prepare, { timeout: 2000 });
    return () => window.cancelIdleCallback(idle);
  }, []);

  // Open ?file=<sample> links directly.
  useEffect(() => {
    const requested = new URLSearchParams(window.location.search).get('file');
    const sample = SAMPLES.find((s) => s.file === requested);
    if (sample) open(sampleUrl(sample.file), sample.file, sample.file);
  }, [open]);

  useEffect(() => {
    const params = new URLSearchParams(window.location.search);
    if (source?.sample) params.set('file', source.sample);
    else params.delete('file');
    if (previewImg) params.set('preview_img', 'true');
    else params.delete('preview_img');
    const query = params.toString();
    window.history.replaceState(null, '', `${window.location.pathname}${query ? `?${query}` : ''}`);
  }, [source, previewImg]);

  const onDrop = (event: DragEvent) => {
    event.preventDefault();
    setDragging(false);
    // Where the files are, so an assembly finds its parts in a folder given before.
    for (const item of event.dataTransfer.items) {
      const withHandle = item as DataTransferItem & { getAsFileSystemHandle?: () => Promise<FileSystemHandle | null> };
      void withHandle
        .getAsFileSystemHandle?.()
        .then((handle) => handle?.kind === 'file' && setFileHandle(handle as FileSystemFileHandle))
        .catch(() => undefined);
    }
    void droppedFiles(event.dataTransfer).then(openAll);
  };

  // Chrome and Edge tell where a picked file is; the plain file input does not.
  const browse = () => {
    const picker = window as { showOpenFilePicker?: (options: object) => Promise<FileSystemFileHandle[]> };
    if (!picker.showOpenFilePicker) {
      inputRef.current?.click();
      return;
    }
    // Called on window: taken off it, the browser refuses the call.
    picker.showOpenFilePicker({ multiple: true, id: 'uniview-open', types: FILE_PICKER_TYPES }).then(
      async (handles) => {
        handles.forEach(setFileHandle);
        openAll(await Promise.all(handles.map((handle) => handle.getFile())));
      },
      () => undefined, // closed without a file
    );
  };

  const onUrl = (event: FormEvent) => {
    event.preventDefault();
    const value = url.trim();
    if (value) open(value);
  };

  const onLoad = useCallback((loaded: DocumentInfo) => setInfo(loaded), []);
  const onError = useCallback((failure: ViewerError) => setError(failure), []);

  return (
    <div
      className={`app${dragging ? ' app-dragging' : ''}`}
      onDragOver={(e) => {
        e.preventDefault();
        setDragging(true);
      }}
      onDragLeave={(e) => {
        if (e.currentTarget === e.target) setDragging(false);
      }}
      onDrop={onDrop}
    >
      <header className="app-header">
        <button className="icon-button menu-button" aria-label="Samples and file info" aria-expanded={menuOpen} onClick={() => setMenuOpen((v) => !v)}>
          <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
            <path d="M4 6h16M4 12h16M4 18h16" />
          </svg>
        </button>
        <a className="brand" href="./" onClick={(e) => (e.preventDefault(), setSource(null), setMenuOpen(false))}>
          <span className="brand-mark" aria-hidden="true">
            <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinejoin="round">
              <path d="M12 3 4 7.5v9L12 21l8-4.5v-9z" />
              <path d="M4 7.5 12 12l8-4.5M12 12v9" />
            </svg>
          </span>
          <span className="brand-name">UniView</span>
          <span className="brand-tag">demo</span>
        </a>
        <nav className="header-links" aria-label="Project">
          <a href="https://manu14357.github.io/uniview/">Docs</a>
          <a href="https://www.npmjs.com/package/univiewer">npm</a>
        </nav>
        <div className="header-actions">
          <div className="segmented" role="radiogroup" aria-label="Theme">
            {(['light', 'auto', 'dark'] as const).map((mode) => (
              <button key={mode} role="radio" aria-checked={theme === mode} className={theme === mode ? 'active' : ''} onClick={() => setTheme(mode)}>
                {mode === 'auto' ? 'Auto' : mode === 'light' ? 'Light' : 'Dark'}
              </button>
            ))}
          </div>
          <a className="icon-button" href="https://github.com/manu14357/uniview" target="_blank" rel="noreferrer" aria-label="GitHub repository">
            <svg viewBox="0 0 24 24" width="20" height="20" fill="currentColor" aria-hidden="true">
              <path d="M12 .5a12 12 0 0 0-3.8 23.4c.6.1.8-.3.8-.6v-2.1c-3.3.7-4-1.6-4-1.6-.6-1.4-1.4-1.8-1.4-1.8-1.1-.8.1-.7.1-.7 1.2.1 1.9 1.2 1.9 1.2 1.1 1.8 2.8 1.3 3.5 1 .1-.8.4-1.3.8-1.6-2.7-.3-5.5-1.3-5.5-5.9 0-1.3.5-2.4 1.2-3.2-.1-.3-.5-1.5.1-3.2 0 0 1-.3 3.3 1.2a11.5 11.5 0 0 1 6 0C17.3 4.6 18.3 5 18.3 5c.6 1.7.2 2.9.1 3.2.8.8 1.2 1.9 1.2 3.2 0 4.6-2.8 5.6-5.5 5.9.4.4.8 1.1.8 2.2v3.3c0 .3.2.7.8.6A12 12 0 0 0 12 .5z" />
            </svg>
          </a>
        </div>
      </header>

      <div className="app-main">
        {menuOpen && <div className="scrim" aria-hidden="true" onClick={() => setMenuOpen(false)} />}
        <aside className={`sidebar${menuOpen ? ' sidebar-open' : ''}`}>
          <section className="panel">
            <button className="dropzone" onClick={browse}>
              <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                <path d="M12 16V4M7 9l5-5 5 5M4 16v3a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-3" />
              </svg>
              <span>
                <strong>Open your own file</strong>
                <small>or drop files or a folder anywhere</small>
              </span>
            </button>
            <input
              ref={inputRef}
              type="file"
              hidden
              multiple
              accept={ACCEPTED_EXTENSIONS.join(',')}
              onChange={(e) => {
                openAll([...(e.target.files ?? [])]);
                e.target.value = '';
              }}
            />
            <form className="url-form" onSubmit={onUrl}>
              <input type="url" placeholder="or paste a file URL" value={url} onChange={(e) => setUrl(e.target.value)} aria-label="File URL" />
              <button type="submit" disabled={!url.trim()}>
                Open
              </button>
            </form>
            <label className="check">
              <input type="checkbox" checked={previewImg} onChange={(e) => setPreviewImg(e.target.checked)} />
              3D files: show the saved picture first
            </label>
            <p className="privacy-note">
              <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                <rect x="5" y="11" width="14" height="10" rx="2" />
                <path d="M8 11V7a4 4 0 0 1 8 0v4" />
              </svg>
              Files stay in this tab. Nothing is uploaded.
            </p>
          </section>

          <section className="panel samples">
            <h2>Samples</h2>
            {GROUPS.map((group) => (
              <div key={group} className="sample-group">
                <h3>{group}</h3>
                <ul>
                  {SAMPLES.filter((s) => s.group === group).map((sample) => (
                    <li key={sample.file}>
                      <button
                        className={`sample${source?.sample === sample.file ? ' sample-active' : ''}`}
                        aria-current={source?.sample === sample.file || undefined}
                        onPointerEnter={() => previewImg || prepareSample(sample)}
                        onFocus={() => previewImg || prepareSample(sample)}
                        onClick={() => open(sampleSource(sample.file), sample.file, sample.file)}
                      >
                        <Badge sample={sample} />
                        <span className="sample-text">
                          <span className="sample-title">{sample.title}</span>
                          <span className="sample-detail">
                            {sample.logo && `.${extension(sample.file)} · `}
                            {sample.detail}
                          </span>
                        </span>
                      </button>
                    </li>
                  ))}
                </ul>
              </div>
            ))}
          </section>
        </aside>

        <main className="stage">
          {source ? (
            <>
              <div className="file-bar">
                {error ? (
                  <span className="file-status">Not opened</span>
                ) : info ? (
                  <dl className="info">
                    <div>
                      <dt>Format</dt>
                      <dd>{info.format === 'prt' || info.format === 'asm' ? (info.version ?? info.format) : info.format.toUpperCase()}</dd>
                    </div>
                    <div>
                      <dt>Size</dt>
                      <dd>{formatBytes(info.fileSize)}</dd>
                    </div>
                    {info.pageCount > 1 && (
                      <div>
                        <dt>{info.format === 'dwg' || info.format === 'dxf' ? 'Layouts' : info.pages ? 'Sheets' : 'Pages'}</dt>
                        <dd>{info.pageCount}</dd>
                      </div>
                    )}
                    {info.layers && (
                      <div>
                        <dt>Layers</dt>
                        <dd>{info.layers.length}</dd>
                      </div>
                    )}
                    {info.version && info.format !== 'prt' && info.format !== 'asm' && (
                      <div>
                        <dt>{formatFamily(info.format) === 'cad' || formatFamily(info.format) === 'model' ? 'Version' : 'Encoding'}</dt>
                        <dd>{info.version}</dd>
                      </div>
                    )}
                    {info.title && (
                      <div className="info-title">
                        <dt>Title</dt>
                        <dd>{info.title}</dd>
                      </div>
                    )}
                  </dl>
                ) : (
                  <span className="file-status">Opening…</span>
                )}
              </div>
              <UniView
              allowDrag
                key={source.sample ?? (typeof source.file === 'string' ? source.file : undefined)}
                file={source.file}
                fileName={source.name}
                theme={theme}
                previewImg={previewImg}
                onLoad={onLoad}
                onError={onError}
                resolveFile={(name, { path }) => source.parts?.get(name.toLowerCase()) ?? localPart(path, source.file, source.name)}
                className="viewer"
              />
            </>
          ) : (
            <Welcome onOpen={(sample) => open(sampleSource(sample.file), sample.file, sample.file)} onBrowse={browse} />
          )}
        </main>
      </div>
      {dragging && (
        <div className="drop-overlay" aria-hidden="true">
          <div>Drop files or a folder to open them</div>
        </div>
      )}
    </div>
  );
}

/** Samples worth trying first, and what to try with each. */
const TRY: [file: string, label: string, hint: string][] = [
  ['nist-ftc-06.sldprt', 'SolidWorks part', 'Drag to turn it, scroll to zoom, pick a standard view.'],
  ['nist-mtc-assembly.jt', 'Assembly, 86 parts', 'Open Parts to find, select and hide parts.'],
  ['nist-ctc-05.prt', 'Siemens NX part', 'Same viewer, another CAD program. Try Edges.'],
  ['floor-plan.dwg', 'AutoCAD drawing', 'Turn layers off, switch layouts, export to PDF.'],
  ['product-brief.pdf', 'PDF document', 'Select text and follow links.'],
  ['sales-report.xlsx', 'Excel workbook', 'Switch sheets and scroll 480 rows.'],
];

function Welcome({ onOpen, onBrowse }: { onOpen: (sample: Sample) => void; onBrowse: () => void }) {
  const samples = TRY.map(([file, label, hint]) => ({ sample: SAMPLES.find((s) => s.file === file)!, label, hint })).filter((t) => t.sample);
  return (
    <div className="welcome">
      <div className="welcome-inner">
        <p className="eyebrow">React component · MIT</p>
        <h1>Open CAD models and documents in the browser.</h1>
        <p className="lead">
          UniView shows 3D CAD parts and assemblies, DWG drawings, PDF, Word, Excel, PowerPoint, images and email with one component. The file is read on this page: no plugin, no server, nothing uploaded.
        </p>
        <div className="welcome-actions">
          <button className="primary" onClick={onBrowse}>
            Open your own file
          </button>
          <span className="welcome-or">or drop a file, or the folder of an assembly, anywhere on this page</span>
        </div>

        <h2 className="welcome-heading">Try a sample</h2>
        <ul className="try-grid">
          {samples.map(({ sample, label, hint }) => (
            <li key={sample.file}>
              <button className="try-card" onPointerEnter={() => prepareSample(sample)} onFocus={() => prepareSample(sample)} onClick={() => onOpen(sample)}>
                <span className="try-top">
                  <Badge sample={sample} />
                  <span className="try-label">{label}</span>
                </span>
                <span className="try-hint">{hint}</span>
              </button>
            </li>
          ))}
        </ul>

        <dl className="facts">
          <div>
            <dt>20–40 ms</dt>
            <dd>to open a usual CAD part once its engine is loaded</dd>
          </div>
          <div>
            <dt>Under 1 MB</dt>
            <dd>for most 3D engines, each loaded only for its own format</dd>
          </div>
          <div>
            <dt>Private</dt>
            <dd>files stay in the browser; nothing is sent to a server</dd>
          </div>
        </dl>

        <div className="install">
          <pre className="snippet">
            <code>
              <span className="code-muted">$</span> npm install univiewer{'\n\n'}
              <span className="code-key">import</span> {'{ UniView }'} <span className="code-key">from</span> <span className="code-str">'univiewer'</span>;{'\n'}
              <span className="code-key">import</span> <span className="code-str">'univiewer/style.css'</span>;{'\n\n'}
              {'<UniView file={fileOrUrl} />'}
            </code>
          </pre>
          <p>
            One component for every format. Read the <a href="https://manu14357.github.io/uniview/">docs</a> for assemblies, preloading and hosting the engines.
          </p>
          <p className="trademarks">Product names and logos are trademarks of their owners; UniView is not affiliated with them. Logos from Simple Icons.</p>
        </div>
      </div>
    </div>
  );
}
