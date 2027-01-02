import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { usePublishControls } from '../../../core/controls';
import { useLatest } from '../../../core/hooks';
import { detectFormat } from '../../../core/formats';
import { FetchError, loadSource } from '../../../core/loadSource';
import type { RendererProps, ResolveFile } from '../../../core/types';
import { CubeIcon, EdgesIcon, PartsIcon, RulerIcon, SplitIcon } from '../../../ui/icons';
import { LoadingPanel } from '../../../ui/Panels';
import { SplitPane } from '../../../ui/SplitPane';
import { ToolButton } from '../../../ui/Toolbar';
import { engineFor } from '../formats';
import { STANDARD_VIEWS, type StandardView } from './camera';
import { Assembly, baseName, readParts } from './assembly';
import {
  allowFolders,
  directoryPicker,
  foldersToAllow,
  grantedFolder,
  partResolver,
  pickedFiles,
  rememberFolder,
  type DirectoryPicker,
  type PartFolder,
} from './folder';
import { openModel, READERS } from './modelClient';
import { takeModelRead } from './preload';
import { ModelStage, type StageHandle } from './ModelStage';
import { ModelView } from './ModelView';
import { outerOf, partScene } from './partScene';
import { recallPart } from './recall';
import { formatLength } from './lengths';
import type { MeasureHandle } from './measure/MeasureLayer';
import { modelPalette } from './palette';
import { pathTo, selectedNodes, shownNodes } from './parts';
import { PartsPanel } from './PartsPanel';
import { PartView } from './PartView';
import type { ModelFormat } from './format';
import type { ModelInfo, ModelScene } from './protocol';

/** Only for those who measure. */
const MeasureLayer = lazy(() => import('./measure/MeasureLayer'));

/** Files downloaded at the same time. The workers read them one after the other, so that none waits for the network. */
const DOWNLOADS = READERS + 4;
/** An assembly is first shown after this time with the parts it has by then. */
const FIRST_LOOK_MS = 250;

/** Shows a model that is still loading now and then. `soFar` gives what there is. */
class Looks {
  private next = performance.now();
  private timer: ReturnType<typeof setTimeout> | undefined;

  constructor(
    private readonly show: (scene: ModelScene) => void,
    private readonly signal: AbortSignal,
  ) {}

  /** Tells that there is more to see. */
  offer(soFar: () => ModelScene): void {
    this.timer ??= setTimeout(() => {
      this.timer = undefined;
      if (this.signal.aborted) return;
      const started = performance.now();
      this.show(soFar());
      // Showing a large model takes a moment: leave most of the time to the loading.
      this.next = performance.now() + Math.max(FIRST_LOOK_MS, 5 * (performance.now() - started));
    }, Math.max(0, this.next - performance.now()));
  }

  /** The next look is not before that. */
  wait(ms: number): void {
    this.next = performance.now() + ms;
  }

  stop(): void {
    clearTimeout(this.timer);
    this.timer = undefined;
  }
}

/** The file that is open. A large one is not kept in memory. */
interface OwnFile {
  name: string;
  format: ModelFormat;
  data?: ArrayBuffer;
}

/**
 * The scene with the parts that are in other files, as far as they are given.
 * `onLook` gets what is there while others are still to come.
 */
async function withParts(
  scene: ModelScene,
  file: OwnFile,
  resolveFile: ResolveFile,
  signal: AbortSignal,
  onProgress: (done: number, known: number) => void,
  onLook: (scene: ModelScene) => void,
): Promise<ModelScene> {
  let asked: ReadonlySet<string> | undefined;
  if (file.format.gather && file.data) {
    const gather = await file.format.gather();
    ({ scene, asked } = await gather(scene, file.name, file.data, {
      read: async (path) => {
        signal.throwIfAborted();
        const source = await resolveFile(baseName(path), { path });
        const loaded = source && (await loadSource(source, { fileName: baseName(path), signal }).catch(() => null));
        return loaded && !loaded.large ? loaded.data : null;
      },
      open: async (bytes) => (await openModel(file.format, file.name, bytes, undefined, undefined, signal)).scene,
      onProgress,
    }));
    signal.throwIfAborted();
    if (scene.info.meshes.length > 0) onLook(scene);
  }
  const assembly = new Assembly(scene);
  const read = async (file: string, path: string) => {
    signal.throwIfAborted();
    if (asked?.has(path)) return null;
    try {
      const source = await resolveFile(file, { path });
      if (!source) return null;
      const recall = recallPart(file);
      const { data, mime, identity, large } = await loadSource(source, { fileName: file, signal, isKnown: recall.isKnown });
      if (recall.found) return recall.found.scene;
      const format = detectFormat({ data, name: file, mime });
      if (!format) return null;
      const fileSize = large?.size ?? data.byteLength; // before the worker takes it
      const { scene: part, readMs } = await openModel(engineFor(format, data), file, large ?? data, undefined, undefined, signal);
      recall.remember(identity, { format, fileSize, scene: part }, readMs, typeof source === 'string');
      return part;
    } catch (cause) {
      assembly.note(`${file}: ${cause instanceof Error ? cause.message : 'The file could not be read.'}`);
      return null;
    }
  };
  const looks = new Looks(onLook, signal);
  looks.wait(FIRST_LOOK_MS);
  await readParts(scene, read, DOWNLOADS, onProgress, (file, part) => {
    assembly.add(file, part);
    looks.offer(() => assembly.scene());
  });
  looks.stop();
  signal.throwIfAborted();
  return assembly.scene();
}

export default function ModelRenderer({
  data,
  large,
  fileName,
  format,
  theme,
  onReady,
  onFail,
  resolveFile,
  allowMeasure = true,
}: RendererProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<ModelView | null>(null);
  const stageRef = useRef<StageHandle>(null);
  const [info, setInfo] = useState<ModelInfo | null>(null);
  const [scene, setScene] = useState<ModelScene | null>(null);
  const [zoom, setZoom] = useState(1);
  const [hidden, setHidden] = useState<ReadonlySet<number>>(new Set());
  const [selected, setSelected] = useState<number | null>(null);
  /** Shows the selected part in a panel of its own, except the one whose panel was closed. */
  const [hasPartView, setHasPartView] = useState(true);
  const [closedPart, setClosedPart] = useState<number | null>(null);
  /** The part from which the user went to the assembly that is selected now. */
  const [inner, setInner] = useState<number | null>(null);
  const [edges, setEdges] = useState(true);
  const [partsOpen, setPartsOpen] = useState(false);
  const [viewsOpen, setViewsOpen] = useState(false);
  const [isMeasuring, setIsMeasuring] = useState(false);
  const measureRef = useRef<MeasureHandle>(null);
  const partMeasureRef = useRef<MeasureHandle>(null);
  const select = useCallback((node: number | null) => {
    setSelected(node);
    setInner(null);
    setClosedPart(null);
  }, []);
  const [progress, setProgress] = useState<string | null>(null);
  /** How much of a large file is read. */
  const [read, setRead] = useState<number>();
  const callbacks = useLatest({ onReady, onFail, resolveFile });
  const themeRef = useLatest(theme);
  /** In an assembly that was reached from a part, the part stays marked. */
  const marked = inner ?? selected;
  const stateRef = useLatest({ hidden, marked });
  /** The model as its own file holds it, before parts from other files. */
  const baseRef = useRef<ModelScene | null>(null);
  const signalRef = useRef<AbortSignal | null>(null);
  const ownFile = useLatest<OwnFile>({ name: baseName(fileName), format: engineFor(format, data), data: large ? undefined : data });
  const folderInput = useRef<HTMLInputElement | null>(null);

  /** Shows a scene, and then the same one with ever more parts. Another one, with other geometry, takes its place. */
  const shows = useCallback(
    (signal: AbortSignal, onFirst?: (scene: ModelScene) => void) => {
      let before: ModelScene | null = null;
      return (scene: ModelScene) => {
        const view = viewRef.current;
        if (signal.aborted || !view) return;
        const { nodes } = scene.info;
        const isFirst = before?.blocks[0] !== scene.blocks[0] || before === null;
        // Those of a draft are not the ones that come after it.
        const known = !isFirst && before!.info.draft === scene.info.draft ? before!.info.nodes : [];
        const isKnown = known.length > 0;
        // The user may have hidden parts since the last time, and the file shows others.
        const now = new Set(isKnown ? stateRef.current.hidden : []);
        nodes.forEach(({ hidden = false }, i) => {
          if (hidden === (known[i]?.hidden ?? false)) return;
          if (hidden) now.add(i);
          else now.delete(i);
        });
        const isStart = before === null;
        before = scene;
        if (isFirst) view.setScene(scene);
        else view.growScene(scene);
        const shown = shownNodes(nodes, now);
        const isMarked = selectedNodes(nodes, isKnown ? stateRef.current.marked : null);
        view.setParts(
          (node) => shown[node],
          (node) => isMarked[node],
        );
        if (!isKnown) select(null);
        setHidden(now);
        setInfo(scene.info);
        setScene(scene);
        if (isStart) onFirst?.(scene);
      };
    },
    [stateRef, select],
  );

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    const controller = new AbortController();
    signalRef.current = controller.signal;
    let view: ModelView | undefined;
    const show = shows(controller.signal, ({ info: { version } }) => callbacks.current.onReady({ pageCount: 1, version }));
    const start = () => {
      if (controller.signal.aborted) return;
      // Before the GL view, which can wait for the GPU: the worker reads meanwhile.
      const looks = new Looks((scene) => {
        show(scene);
        setProgress('model');
      }, controller.signal);
      const onLook = (soFar: () => ModelScene) => looks.offer(soFar);
      const onRead = (fraction: number) => {
        if (!controller.signal.aborted) setRead(fraction < 1 ? fraction : undefined);
      };
      const read =
        takeModelRead(data, onLook, onRead) ??
        openModel(engineFor(format, data), fileName, large ?? data.slice(0), onLook, onRead, controller.signal);
      const opening = read.then(
        async ({ scene }) => {
          looks.stop();
          setProgress(null);
          baseRef.current = scene;
          if (!scene.info.nodes.some((node) => node.missing)) return scene;
          // The host's files, and folders granted earlier in this tab.
          const resolve = await partResolver(callbacks.current.resolveFile, fileName);
          if (!resolve) return scene;
          const started = performance.now();
          if (scene.info.meshes.length > 0) show(scene);
          const whole = await withParts(
            scene,
            ownFile.current,
            resolve,
            controller.signal,
            (done, known) => {
              // Drawing it would take longer than reading a few parts.
              if (performance.now() - started > 300) setProgress(`${done} of ${known} parts`);
            },
            show,
          );
          setProgress(null);
          return whole;
        },
      );
      try {
        view = new ModelView(host, modelPalette(themeRef.current), {
          onZoom: setZoom,
          onPick: select,
          onTurn: (yaw, pitch) => stageRef.current?.turn(yaw, pitch),
          onPivot: (at) => stageRef.current?.pivot(at),
        });
      } catch (cause) {
        opening.catch(() => undefined);
        callbacks.current.onFail({
          code: 'WEBGL_UNAVAILABLE',
          message: 'This model needs WebGL2, which is turned off or not supported in this browser.',
          format,
          cause,
        });
        return;
      }
      viewRef.current = view;
      opening.then(
        (scene) => {
          show(scene);
          if (!controller.signal.aborted) view?.finishScene();
        },
        (cause) => {
          if (controller.signal.aborted) return;
          const message = cause instanceof Error ? cause.message : 'The model could not be read.';
          const code = cause instanceof FetchError ? 'FETCH_FAILED' : 'PARSE_FAILED';
          callbacks.current.onFail({ code, message, format, cause });
        },
      );
    };
    // React's strict mode runs each effect twice at once; read the file only once.
    queueMicrotask(start);
    return () => {
      controller.abort();
      view?.destroy();
      viewRef.current = null;
    };
  }, [data, large, fileName, format, callbacks, ownFile, themeRef, shows, select]);

  useEffect(() => {
    viewRef.current?.setPalette(modelPalette(theme));
  }, [theme]);
  useEffect(() => {
    viewRef.current?.setEdges(edges);
  }, [edges]);
  useEffect(() => {
    if (!info) return;
    const shown = shownNodes(info.nodes, hidden);
    const isMarked = selectedNodes(info.nodes, marked);
    viewRef.current?.setParts(
      (node) => shown[node],
      (node) => isMarked[node],
    );
  }, [info, hidden, marked]);

  /** Reads the parts again, with the folders the user has given since, and shows the result. */
  const reread = () => {
    const base = baseRef.current;
    const view = viewRef.current;
    const signal = signalRef.current;
    if (!base || !view || !signal) return;
    const shownBefore = info;
    const show = shows(signal);
    setProgress('Reading parts…');
    setInfo(null);
    partResolver(callbacks.current.resolveFile, fileName)
      .then((resolve) =>
        resolve ? withParts(base, ownFile.current, resolve, signal, (done, known) => setProgress(`${done} of ${known} parts`), show) : base,
      )
      .then(
        (scene) => {
          if (signal.aborted) return;
          show(scene);
          view.finishScene();
          setProgress(null);
        },
        () => {
          if (signal.aborted) return;
          setInfo(shownBefore);
          setProgress(null);
        },
      );
  };
  const addFolder = (folder: PartFolder, handle?: Awaited<ReturnType<DirectoryPicker>>) => {
    rememberFolder(folder, handle);
    reread();
  };
  /** Asks for the folder of the assembly: the browser lets a page read only what the user gives it. */
  const chooseFolder = () => {
    const pick = directoryPicker();
    if (!pick) {
      folderInput.current?.click();
      return;
    }
    pick({ id: 'uniview-parts', mode: 'read' }).then(
      (folder) => addFolder(grantedFolder(folder), folder),
      () => undefined, // the user closed the picker
    );
  };

  const toggle = (node: number) =>
    setHidden((previous) => {
      const next = new Set(previous);
      if (!next.delete(node)) next.add(node);
      return next;
    });
  const showAll = (visible: boolean) =>
    setHidden(
      new Set(
        visible ? [] : info?.nodes.flatMap((node, i) => (node.parent === undefined ? [i] : [])),
      ),
    );

  const isPartClosed = closedPart !== null && closedPart === selected;
  const part = useMemo(
    () => (hasPartView && !isPartClosed && scene && selected !== null ? partScene(scene, selected) : null),
    [hasPartView, isPartClosed, scene, selected],
  );
  /** What is measured from the start: the selected part, where it has no panel of its own, or all. */
  const isMeasured = useMemo(() => {
    const nodes = scene?.info.nodes ?? [];
    const shown = shownNodes(nodes, hidden);
    const isMarked = selected !== null && !part ? selectedNodes(nodes, selected) : null;
    return (node: number) => shown[node] && (isMarked?.[node] ?? true);
  }, [scene, hidden, selected, part]);
  const escape = () => {
    if (!isMeasuring) select(null);
    else if (!measureRef.current?.clear() && !partMeasureRef.current?.clear()) setIsMeasuring(false);
  };
  const togglePartView = () => {
    // After a part was closed, the button brings it back.
    if (!isPartClosed) setHasPartView((v) => !v);
    setClosedPart(null);
  };
  const outer = useMemo(() => (part && selected !== null ? outerOf(scene!, selected) : null), [part, scene, selected]);
  const showOuter = () => {
    if (outer === null) {
      viewRef.current?.showAll(); // it is the whole model
      return;
    }
    select(outer);
    setInner(inner ?? selected);
  };
  const findSelected = () => {
    if (!info || selected === null) return;
    const path = pathTo(info.nodes, selected);
    if (path.some((node) => hidden.has(node))) setHidden(new Set([...hidden].filter((node) => !path.includes(node))));
    viewRef.current?.showNodes(selectedNodes(info.nodes, selected));
  };

  usePublishControls(
    info
      ? {
          zoom,
          zoomIn: () => viewRef.current?.zoomBy(1.25),
          zoomOut: () => viewRef.current?.zoomBy(0.8),
          fit: () => viewRef.current?.showAll(),
          fitLabel: 'Fit model',
          isLoading: progress !== null,
          tools: (
            <>
              <ToolButton label="Parts" active={partsOpen} onClick={() => setPartsOpen((v) => !v)}>
                <PartsIcon />
              </ToolButton>
              <ToolButton label="Show the selected part on its own" active={hasPartView} onClick={togglePartView}>
                <SplitIcon />
              </ToolButton>
              {allowMeasure && info.meshes.length > 0 && (
                <ToolButton label="Measure" active={isMeasuring} onClick={() => setIsMeasuring((v) => !v)}>
                  <RulerIcon />
                </ToolButton>
              )}
              <ToolButton label="Edges" active={edges} onClick={() => setEdges((v) => !v)}>
                <EdgesIcon />
              </ToolButton>
              <ToolButton
                label="Standard views"
                active={viewsOpen}
                onClick={() => setViewsOpen((v) => !v)}
              >
                <CubeIcon />
              </ToolButton>
            </>
          ),
        }
      : {},
  );

  const facts = useMemo(() => {
    if (!info) return null;
    const [x0, y0, z0, x1, y1, z1] = info.bounds;
    const missing = info.nodes.filter((node) => node.missing).length;
    const notes = [...info.notes];
    if (missing > 0)
      notes.unshift(
        `${missing.toLocaleString()} ${missing === 1 ? 'part is' : 'parts are'} in files that are not loaded.`,
      );
    return { size: [x1 - x0, y1 - y0, z1 - z0].map(formatLength).join(' × '), notes, missing };
  }, [info]);
  // Without its parts an assembly would be an empty picture: name them instead.
  const wanted = useMemo(() => {
    if (!info || info.meshes.length > 0 || progress) return [];
    return [...new Set(info.nodes.flatMap(({ missing }) => (missing ? [baseName(missing)] : [])))];
  }, [info, progress]);
  // Folders given on an earlier visit, which the browser wants to confirm.
  const [toAllow, setToAllow] = useState<string[]>([]);
  useEffect(() => {
    if (wanted.length === 0) return;
    let live = true;
    void foldersToAllow().then((names) => live && setToAllow(names));
    return () => {
      live = false;
    };
  }, [wanted]);
  const allow = () => {
    allowFolders().then(
      (allowed) => {
        setToAllow([]);
        if (allowed) reread();
      },
      () => setToAllow([]),
    );
  };
  const selectedName = selected !== null ? info?.nodes[selected]?.name : undefined;

  return (
    <div className="uv-cad">
      <div className="uv-cad-main">
        <SplitPane
          label="Width of the model beside the selected part"
          first={
            <ModelStage
              hostRef={hostRef}
              viewRef={viewRef}
              stageRef={stageRef}
              label="3D model"
              hasCube={info !== null && wanted.length === 0}
              onEscape={escape}
              onFind={findSelected}
            >
              <input
                ref={(input) => {
                  folderInput.current = input;
                  input?.setAttribute('webkitdirectory', ''); // a whole folder, where there is no folder picker
                }}
                type="file"
                multiple
                hidden
                onChange={(event) => {
                  const files = event.target.files;
                  if (files?.length) addFolder(pickedFiles(Array.from(files)));
                  event.target.value = '';
                }}
              />
              {!info && (
                <div className="uv-overlay">
                  <LoadingPanel label="Reading model…" detail={progress ?? fileName} progress={read} />
                </div>
              )}
              {wanted.length > 0 && (
                <div className="uv-model-wanted">
                  <div>
                    <p>
                      <strong>The parts of this assembly are in other files.</strong>
                    </p>
                    <p>
                      A web page may read only the files you give it. Open the assembly together with its parts, or
                      allow their folder once.
                    </p>
                    <p className="uv-model-wanted-action">
                      {toAllow.length > 0 ? (
                        <>
                          <button type="button" className="uv-button" onClick={allow}>
                            Allow access to “{toAllow[0]}”{toAllow.length > 1 ? ` and ${toAllow.length - 1} more` : ''}
                          </button>{' '}
                          <button type="button" className="uv-link" onClick={chooseFolder}>
                            or choose another folder
                          </button>
                        </>
                      ) : (
                        <button type="button" className="uv-button" onClick={chooseFolder}>
                          Choose the assembly's folder
                        </button>
                      )}
                    </p>
                    <p className="uv-model-wanted-tip">
                      Choose a folder above your projects, such as the whole drive's work folder, and every assembly in
                      it opens with its parts. Chrome and Edge remember it.
                    </p>
                    <p>It needs these files:</p>
                    <ul>
                      {wanted.slice(0, 8).map((file) => (
                        <li key={file}>{file}</li>
                      ))}
                      {wanted.length > 8 && <li>and {(wanted.length - 8).toLocaleString()} more</li>}
                    </ul>
                  </div>
                </div>
              )}
              {isMeasuring && allowMeasure && scene && viewRef.current && progress === null && wanted.length === 0 && (
                <Suspense>
                  <MeasureLayer view={viewRef.current} scene={scene} isShown={isMeasured} handleRef={measureRef} />
                </Suspense>
              )}
              {viewsOpen && info && (
                <div className="uv-popover uv-model-views" role="dialog" aria-label="Standard views">
                  {(Object.keys(STANDARD_VIEWS) as StandardView[]).map((name) => (
                    <button
                      key={name}
                      type="button"
                      className="uv-menu-item"
                      onClick={() => {
                        viewRef.current?.setView(name);
                        setViewsOpen(false);
                      }}
                    >
                      <span className="uv-menu-label">{name}</span>
                    </button>
                  ))}
                </div>
              )}
            </ModelStage>
          }
          second={
            part && (
              <PartView
                mainRef={viewRef}
                scene={part}
                node={selected!}
                inner={inner}
                theme={theme}
                edges={edges}
                measureRef={isMeasuring && allowMeasure ? partMeasureRef : undefined}
                onEscape={escape}
                onPick={select}
                onOuter={showOuter}
                onFind={findSelected}
                onClose={() => setClosedPart(selected)}
              />
            )
          }
        />
        {partsOpen && info && (
          <PartsPanel
            nodes={info.nodes}
            hidden={hidden}
            selected={selected}
            onSelect={select}
            onToggle={toggle}
            onAll={showAll}
            onClose={() => setPartsOpen(false)}
          />
        )}
      </div>
      <div className="uv-statusbar">
        <div className="uv-model-notes" title={facts?.notes.join('\n')}>
          {selectedName ?? (info && progress ? `Loading ${progress}…` : facts?.notes[0])}
        </div>
        <div className="uv-status-info">
          {facts && facts.missing > 0 && wanted.length === 0 && !progress && (
            <button type="button" className="uv-link" onClick={chooseFolder}>
              Load the missing parts
            </button>
          )}
          {facts && (
            <span className="uv-coords" title="Size of the model in millimetres">
              {facts.size} mm
            </span>
          )}
        </div>
      </div>
    </div>
  );
}
