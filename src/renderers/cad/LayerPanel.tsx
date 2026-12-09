import { useMemo, useState } from 'react';
import { CloseIcon, EyeIcon, EyeOffIcon, SearchIcon } from '../../ui/icons';

export interface LayerRow {
  name: string;
  color: string;
  visible: boolean;
}

interface LayerPanelProps {
  layers: LayerRow[];
  lineweights: boolean;
  onLineweights: (enabled: boolean) => void;
  onToggle: (name: string, visible: boolean) => void;
  onAll: (visible: boolean) => void;
  onClose: () => void;
}

export function LayerPanel({ layers, lineweights, onLineweights, onToggle, onAll, onClose }: LayerPanelProps) {
  const [query, setQuery] = useState('');
  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return q ? layers.filter((l) => l.name.toLowerCase().includes(q)) : layers;
  }, [layers, query]);
  const visibleCount = layers.filter((l) => l.visible).length;

  return (
    <aside className="uv-side-panel" aria-label="Layers">
      <div className="uv-side-header">
        <span className="uv-side-title">
          Layers <span className="uv-muted">{visibleCount}/{layers.length}</span>
        </span>
        <button type="button" className="uv-btn" aria-label="Close layers" title="Close" onClick={onClose}>
          <CloseIcon />
        </button>
      </div>
      <label className="uv-search">
        <SearchIcon />
        <input
          type="search"
          placeholder="Filter layers"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          aria-label="Filter layers"
        />
      </label>
      <div className="uv-side-actions">
        <button type="button" className="uv-link" onClick={() => onAll(true)}>
          Show all
        </button>
        <button type="button" className="uv-link" onClick={() => onAll(false)}>
          Hide all
        </button>
        <label className="uv-check">
          <input type="checkbox" checked={lineweights} onChange={(e) => onLineweights(e.target.checked)} />
          Lineweights
        </label>
      </div>
      <ul className="uv-layer-list">
        {filtered.map((layer) => (
          <li key={layer.name}>
            <button
              type="button"
              className={`uv-layer${layer.visible ? '' : ' uv-layer-hidden'}`}
              onClick={() => onToggle(layer.name, !layer.visible)}
              aria-pressed={layer.visible}
              title={layer.visible ? `Hide ${layer.name}` : `Show ${layer.name}`}
            >
              <span className="uv-swatch" style={{ background: layer.color }} />
              <span className="uv-layer-name">{layer.name || '(unnamed)'}</span>
              {layer.visible ? <EyeIcon /> : <EyeOffIcon />}
            </button>
          </li>
        ))}
        {filtered.length === 0 && <li className="uv-muted uv-empty">No layers match.</li>}
      </ul>
    </aside>
  );
}
