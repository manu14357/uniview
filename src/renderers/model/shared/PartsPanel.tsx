import { useEffect, useMemo, useRef, useState } from 'react';
import { ChevronRightIcon, CloseIcon, EyeIcon, EyeOffIcon, SearchIcon } from '../../../ui/icons';
import { partsTree, pathTo, shownNodes } from './parts';
import type { ModelNode } from './protocol';

interface PartsPanelProps {
  nodes: ModelNode[];
  hidden: ReadonlySet<number>;
  selected: number | null;
  onSelect: (node: number | null) => void;
  onToggle: (node: number) => void;
  onAll: (visible: boolean) => void;
  onClose: () => void;
}

/** Rows drawn at once; a search finds the rest. */
const MAX_ROWS = 500;

export function PartsPanel({ nodes, hidden, selected, onSelect, onToggle, onAll, onClose }: PartsPanelProps) {
  const [query, setQuery] = useState('');
  const { roots, children } = useMemo(() => partsTree(nodes), [nodes]);
  // A single root says no more than the file name: start with it open.
  const [open, setOpen] = useState<ReadonlySet<number>>(() => new Set(roots.length === 1 ? roots : []));
  const shown = useMemo(() => shownNodes(nodes, hidden), [nodes, hidden]);
  const selectedRow = useRef<HTMLLIElement>(null);

  // A part picked in the model is brought into view.
  useEffect(() => {
    if (selected === null) return;
    setOpen((previous) => new Set([...previous, ...pathTo(nodes, selected).slice(0, -1)]));
  }, [nodes, selected]);
  useEffect(() => {
    // New browsers return a promise here, which React would take for a clean-up.
    void selectedRow.current?.scrollIntoView({ block: 'nearest' });
  }, [selected, open]);

  const rows = useMemo(() => {
    const found: { node: number; depth: number }[] = [];
    const q = query.trim().toLowerCase();
    if (q) {
      for (let i = 0; i < nodes.length && found.length < MAX_ROWS; i++) {
        if (nodes[i].name.toLowerCase().includes(q)) found.push({ node: i, depth: 0 });
      }
      return found;
    }
    const pending = roots.map((node) => ({ node, depth: 0 })).reverse();
    while (pending.length && found.length < MAX_ROWS) {
      const row = pending.pop()!;
      found.push(row);
      if (open.has(row.node)) {
        for (const child of [...children[row.node]].reverse()) pending.push({ node: child, depth: row.depth + 1 });
      }
    }
    return found;
  }, [nodes, roots, children, open, query]);

  const toggleOpen = (node: number) =>
    setOpen((previous) => {
      const next = new Set(previous);
      if (!next.delete(node)) next.add(node);
      return next;
    });

  return (
    <aside className="uv-side-panel" aria-label="Parts">
      <div className="uv-side-header">
        <span className="uv-side-title">
          Parts <span className="uv-muted">{nodes.length.toLocaleString()}</span>
        </span>
        <button type="button" className="uv-btn" aria-label="Close parts" title="Close" onClick={onClose}>
          <CloseIcon />
        </button>
      </div>
      <label className="uv-search">
        <SearchIcon />
        <input
          type="search"
          placeholder="Find a part"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          aria-label="Find a part"
        />
      </label>
      <div className="uv-side-actions">
        <button type="button" className="uv-link" onClick={() => onAll(true)}>
          Show all
        </button>
        <button type="button" className="uv-link" onClick={() => onAll(false)}>
          Hide all
        </button>
      </div>
      <ul className="uv-layer-list">
        {rows.map(({ node, depth }) => {
          const { name, missing } = nodes[node];
          const branch = !query && children[node].length > 0;
          return (
            <li
              key={node}
              ref={node === selected ? selectedRow : undefined}
              className={`uv-part${node === selected ? ' uv-part-selected' : ''}${shown[node] ? '' : ' uv-layer-hidden'}`}
              style={{ paddingLeft: 4 + Math.min(depth, 12) * 14 }}
            >
              <button
                type="button"
                className={`uv-part-fold${open.has(node) ? ' uv-part-open' : ''}`}
                style={{ visibility: branch ? 'visible' : 'hidden' }}
                aria-label={open.has(node) ? `Close ${name}` : `Open ${name}`}
                aria-expanded={branch ? open.has(node) : undefined}
                onClick={() => toggleOpen(node)}
              >
                <ChevronRightIcon />
              </button>
              <button
                type="button"
                className="uv-part-name"
                aria-pressed={node === selected}
                title={missing ? `${name} — file not loaded: ${missing}` : name}
                onClick={() => onSelect(node === selected ? null : node)}
              >
                {name || '(unnamed)'}
                {missing && <span className="uv-part-missing">not loaded</span>}
              </button>
              <button
                type="button"
                className="uv-part-eye"
                aria-label={`${hidden.has(node) ? 'Show' : 'Hide'} ${name}`}
                title={hidden.has(node) ? 'Show' : 'Hide'}
                onClick={() => onToggle(node)}
              >
                {shown[node] ? <EyeIcon /> : <EyeOffIcon />}
              </button>
            </li>
          );
        })}
        {rows.length === 0 && <li className="uv-muted uv-empty">No parts match.</li>}
        {rows.length === MAX_ROWS && <li className="uv-muted uv-empty">Search to find more parts.</li>}
      </ul>
    </aside>
  );
}
