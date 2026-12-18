import { useCallback, useEffect, useRef, useState, type DragEvent, type FormEvent } from 'react';
import { ACCEPTED_EXTENSIONS, preloadCad, preloadModel, UniView, type DocumentInfo, type FileSource, type ThemeMode, type ViewerError } from '../src';
import { droppedFiles, fileSet, type FileSet } from './files';
import { SAMPLES, sampleUrl, type Sample } from './samples';

const GROUPS: Sample['group'][] = ['3D models', 'CAD', 'Documents', 'Data', 'Media', 'Text'];

const extension = (file: string) => file.slice(file.lastIndexOf('.') + 1);

const savesData = () =>
  (navigator as Navigator & { connection?: { saveData?: boolean } }).connection?.saveData ?? false;

/** Gets ready for the formats people open most; their engines are small. */
async function prepareFormats() {
  await preloadModel();
  for (const format of ['prt', 'ipt', 'sldprt']) await preloadModel(format);
  await preloadCad();
  for (const format of ['catpart', 'jt', 'glb']) await preloadModel(format);
}

/** 3D samples fetched ahead of a click, by file name. */
const fetched = new Map<string, ArrayBuffer>();

/** The pointer is on a 3D sample: fetch it and its engine, so that a click shows it at once. */
function prepareSample({ file, group }: Sample) {
  if (group !== '3D models' || savesData() || fetched.has(file)) return;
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

export default function App() {
  const [source, setSource] = useState<{ file: FileSource; name?: string; sample?: string; parts?: FileSet['byName'] } | null>(null);
  const [theme, setTheme] = useState<ThemeMode>(initialTheme);
  const [info, setInfo] = useState<DocumentInfo | null>(null);
  const [error, setError] = useState<ViewerError | null>(null);
  const [url, setUrl] = useState('');
  const [dragging, setDragging] = useState(false);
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

  // Most visitors open a drawing or a model: get ready for them once the page is idle.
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
    const query = params.toString();
    window.history.replaceState(null, '', `${window.location.pathname}${query ? `?${query}` : ''}`);
  }, [source]);

  const onDrop = (event: DragEvent) => {
    event.preventDefault();
    setDragging(false);
    void droppedFiles(event.dataTransfer).then(openAll);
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
        <button className="icon-button menu-button" aria-label="Samples and file info" onClick={() => setMenuOpen((v) => !v)}>
          <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
            <path d="M4 6h16M4 12h16M4 18h16" />
          </svg>
        </button>
        <a className="brand" href="./" onClick={(e) => (e.preventDefault(), setSource(null))}>
          <span className="brand-mark" aria-hidden="true">
            <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinejoin="round">
              <path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z" />
              <path d="M14 3v5h5M9 13h6M9 17h4" />
            </svg>
          </span>
          <span className="brand-name">UniView</span>
          <span className="brand-tag">v2</span>
        </a>
        <span className="header-note">3D CAD · DWG · DXF · PDF · Word · Excel · images · email · text, in one React component</span>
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
        <aside className={`sidebar${menuOpen ? ' sidebar-open' : ''}`}>
          <section className="panel">
            <h2>Open a file</h2>
            <button className="dropzone" onClick={() => inputRef.current?.click()}>
              <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                <path d="M12 16V4M7 9l5-5 5 5M4 16v3a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-3" />
              </svg>
              <span>
                <strong>Choose a file</strong> or drop it anywhere
              </span>
              <small>For an assembly, drop its folder. Files stay in your browser; nothing is uploaded.</small>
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
              <input type="url" placeholder="…or paste a file URL" value={url} onChange={(e) => setUrl(e.target.value)} aria-label="File URL" />
              <button type="submit" disabled={!url.trim()}>
                Open
              </button>
            </form>
          </section>

          <section className="panel">
            <h2>Samples</h2>
            {GROUPS.map((group) => (
              <div key={group} className="sample-group">
                <h3>{group}</h3>
                <ul>
                  {SAMPLES.filter((s) => s.group === group).map((sample) => (
                    <li key={sample.file}>
                      <button
                        className={`sample${source?.sample === sample.file ? ' sample-active' : ''}`}
                        onPointerEnter={() => prepareSample(sample)}
                        onFocus={() => prepareSample(sample)}
                        onClick={() => open(sampleSource(sample.file), sample.file, sample.file)}
                      >
                        <span className="sample-ext" data-long={extension(sample.file).length > 5 || undefined}>
                          {extension(sample.file)}
                        </span>
                        <span className="sample-text">
                          <span className="sample-title">{sample.title}</span>
                          <span className="sample-detail">{sample.detail}</span>
                        </span>
                      </button>
                    </li>
                  ))}
                </ul>
              </div>
            ))}
          </section>

          {(info || error) && (
            <section className="panel">
              <h2>{error ? 'Could not open' : 'File info'}</h2>
              {error ? (
                <p className="error-text">
                  <code>{error.code}</code> {error.message}
                </p>
              ) : (
                info && (
                  <dl className="info">
                    <dt>Format</dt>
                    <dd>{info.format === 'prt' || info.format === 'asm' ? (info.version ?? info.format) : info.format.toUpperCase()}</dd>
                    <dt>Size</dt>
                    <dd>{formatBytes(info.fileSize)}</dd>
                    <dt>Opened in</dt>
                    <dd>{(info.loadTimeMs ?? 0).toLocaleString()} ms</dd>
                    {info.pageCount > 1 && (
                      <>
                        <dt>{info.format === 'dwg' || info.format === 'dxf' ? 'Layouts' : info.pages ? 'Sheets' : 'Pages'}</dt>
                        <dd>{info.pageCount}</dd>
                      </>
                    )}
                    {info.layers && (
                      <>
                        <dt>Layers</dt>
                        <dd>{info.layers.length}</dd>
                      </>
                    )}
                    {info.version && (
                      <>
                        <dt>{info.format === 'dwg' || info.format === 'dxf' ? 'Version' : 'Encoding'}</dt>
                        <dd>{info.version}</dd>
                      </>
                    )}
                    {info.title && (
                      <>
                        <dt>Title</dt>
                        <dd>{info.title}</dd>
                      </>
                    )}
                  </dl>
                )
              )}
            </section>
          )}
        </aside>

        <main className="stage">
          {source ? (
            <UniView
              key={source.sample ?? (typeof source.file === 'string' ? source.file : undefined)}
              file={source.file}
              fileName={source.name}
              theme={theme}
              onLoad={onLoad}
              onError={onError}
              resolveFile={(name) => source.parts?.get(name.toLowerCase())}
              className="viewer"
            />
          ) : (
            <Welcome onOpen={(sample) => open(sampleSource(sample.file), sample.file, sample.file)} onBrowse={() => inputRef.current?.click()} />
          )}
        </main>
      </div>
      {dragging && (
        <div className="drop-overlay" aria-hidden="true">
          <div>Drop to open</div>
        </div>
      )}
    </div>
  );
}

function Welcome({ onOpen, onBrowse }: { onOpen: (sample: Sample) => void; onBrowse: () => void }) {
  const features = [
    ['3D parts and assemblies', 'SolidWorks, Inventor, NX, CATIA, Solid Edge, STEP, IGES, JT, glTF and more: turn the model, open its parts tree, hide parts. No CAD program and no server needed.'],
    ['Fast CAD', 'DWG and DXF are read by a Rust engine compiled to WebAssembly, in a worker, and drawn with WebGL2. Most open in well under a tenth of a second.'],
    ['Layers, layouts, export', 'Toggle layers, switch between model space and paper layouts, and export to vector PDF, SVG or PNG.'],
    ['CAD text in any script', 'Japanese, Chinese, Korean and full-width text, which AutoCAD draws with SHX bigfonts, shows with your system\'s fonts.'],
    ['Big files stay smooth', 'PDF pages, spreadsheet cells and text lines are virtualised: only what is on screen is drawn.'],
    ['Safe by default', 'HTML and email bodies render in a sandbox with scripts and remote content blocked.'],
    ['Light and dark', 'Light, dark, or following the system. Try the switch at the top right.'],
  ];
  return (
    <div className="welcome">
      <div className="welcome-inner">
        <h1>Every file, one viewer.</h1>
        <p className="lead">
          UniView is a React component for viewing 3D models, CAD drawings, documents, spreadsheets, images, email and text, right in the browser. Pick a sample or open your own file.
        </p>
        <div className="welcome-actions">
          <button className="primary" onClick={() => onOpen(SAMPLES[0])}>
            Open a 3D model
          </button>
          <button className="secondary" onClick={onBrowse}>
            Open your own file
          </button>
        </div>
        <pre className="snippet">
          <code>{`npm install univiewer

import { UniView } from 'univiewer';
import 'univiewer/style.css';

<UniView file={fileOrUrl} theme="auto" />`}</code>
        </pre>
        <div className="features">
          {features.map(([title, text]) => (
            <div key={title} className="feature">
              <h3>{title}</h3>
              <p>{text}</p>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
