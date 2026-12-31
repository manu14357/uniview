import type { Entry } from './api';
import { dragOut } from './drag';
import { Tile } from './Tile';
import { ClockIcon, FolderIcon, LogoIcon, OpenIcon } from './icons';
import { formatSize, kindOf } from './kinds';

interface StartPageProps {
  recent: Entry[];
  theme: 'light' | 'dark';
  onOpenFile: () => void;
  onOpenFolder: () => void;
  onOpen: (entry: Entry, others: Entry[]) => void;
  onMenu: (entry: Entry, at: { x: number; y: number }) => void;
  onProblem: (cause: unknown) => void;
}

export function StartPage({ recent, theme, onOpenFile, onOpenFolder, onOpen, onMenu, onProblem }: StartPageProps) {
  return (
    <div className="start">
      <div className="start-head">
        <span className="start-mark">
          <LogoIcon size={30} />
        </span>
        <h1>See any file, right away</h1>
        <p>CAD models, drawings and documents, without the programs they were made with. Your files stay on this computer.</p>
        <div className="start-actions">
          <button type="button" className="button button-main button-large" onClick={onOpenFile}>
            <OpenIcon /> Open files
          </button>
          <button type="button" className="button button-large" onClick={onOpenFolder}>
            <FolderIcon /> Browse a folder
          </button>
        </div>
        <p className="start-hint">or drop files and folders anywhere in this window</p>
      </div>
      {recent.length > 0 && (
        <section className="start-recent" aria-label="Recent files">
          <h2>
            <ClockIcon size={16} /> Recent files
          </h2>
          <div className="start-grid">
            {recent.slice(0, 12).map((entry) => (
              <button
                key={entry.path}
                type="button"
                className="card"
                title={entry.path}
                onClick={() => onOpen(entry, recent)}
                draggable
                onDragStart={(event) => dragOut(event, entry.name, [entry.path], onProblem)}
                onContextMenu={(event) => {
                  event.preventDefault();
                  onMenu(entry, { x: event.clientX, y: event.clientY });
                }}
              >
                <Tile entry={entry} theme={theme} />
                <span className="card-name">{entry.name}</span>
                <span className="card-about">
                  {kindOf(entry.name).label} · {formatSize(entry.size)}
                </span>
              </button>
            ))}
          </div>
        </section>
      )}
    </div>
  );
}
