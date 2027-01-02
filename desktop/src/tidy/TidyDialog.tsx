import { useCallback, useDeferredValue, useEffect, useMemo, useRef, useState } from 'react';
import { api } from '../api';
import { PlusIcon } from '../around/icons';
import { Modal } from '../around/Modal';
import { nameOf } from '../around/places';
import { BackIcon, CloseIcon, FolderIcon } from '../icons';
import { plural } from '../state/formats';
import type { Tags } from '../tags';
import { MOST_FILES, previewOf, readFiles, type TidyFiles } from './files';
import { TidyIcon } from './icons';
import { asked, planTidy, type AskedStep, type TidyStep } from './plan';
import { PreviewTable } from './PreviewTable';
import { RuleCard } from './RuleCard';
import { copiesOf, coveredBy, isGood, nameOfRule, newRule, PROPOSALS, withRules, type Rule } from './rules';
import { useRules } from './useRules';
import './tidy.css';

interface TidyDialogProps {
  folder: string;
  isMac: boolean;
  tags: Pick<Tags, 'tags' | 'of'>;
  /** Does the steps. False when the user said no to a question before it. */
  onRun: (folder: string, steps: AskedStep[]) => Promise<boolean>;
  onPickFolder: () => Promise<string | null>;
  onClose: () => void;
}

const NO_FILES: TidyFiles = { entries: [], names: [], isCut: false };

/** `128 files move to 6 folders`, `3 go to the Recycle Bin` … */
function sumOf(steps: readonly TidyStep[], bin: string): string {
  const of = (what: TidyStep['what']) => steps.filter((step) => step.what === what);
  const [moved, renamed, binned, tagged] = (['move', 'rename', 'trash', 'tag'] as const).map(of);
  const folders = new Set(moved.map(({ shown }) => shown.toLowerCase())).size;
  return [
    moved.length && `${moved.length.toLocaleString('en-US')} to ${plural(folders, 'folder')}`,
    renamed.length && `${renamed.length.toLocaleString('en-US')} renamed`,
    binned.length && `${binned.length.toLocaleString('en-US')} to the ${bin}`,
    tagged.length && `${tagged.length.toLocaleString('en-US')} tagged`,
  ]
    .filter(Boolean)
    .join(' · ');
}

/** Rules that tidy up a folder. They do nothing by themselves: first all that would happen is shown, and then the user says so. */
export function TidyDialog({ folder, isMac, tags, onRun, onPickFolder, onClose }: TidyDialogProps) {
  const bin = isMac ? 'Trash' : 'Recycle Bin';
  const { set, others, change, isFull } = useRules(folder);
  const { rules, goesBelow } = set;
  const [files, setFiles] = useState<TidyFiles | null>(null);
  const [problem, setProblem] = useState('');
  const [hasBin, setHasBin] = useState(true);
  const [openId, setOpenId] = useState<string | null>(null);
  const [isAsked, setIsAsked] = useState(false);
  const [hasMore, setHasMore] = useState(false);
  const [removed, setRemoved] = useState<{ rule: Rule; at: number } | null>(null);
  const [steps, setSteps] = useState<TidyStep[] | null>(null);
  const [left, setLeft] = useState<ReadonlySet<string>>(new Set());
  const [isBusy, setIsBusy] = useState(false);
  const body = useRef<HTMLDivElement>(null);
  /** Another answer than the last one is not wanted any more. */
  const turn = useRef(0);
  useEffect(() => () => void turn.current++, []);

  useEffect(() => {
    const separator = folder.includes('\\') ? '\\' : '/';
    api.safety([`${folder.replace(/[\\/]$/, '')}${separator}a`]).then(
      (safety) => setHasBin(safety.hasBin),
      () => setHasBin(false),
    );
  }, [folder]);
  useEffect(() => {
    let isCurrent = true;
    setFiles(null);
    readFiles(folder, goesBelow).then(
      (found) => isCurrent && setFiles(found),
      (cause) => isCurrent && setProblem(String(cause)),
    );
    return () => {
      isCurrent = false;
    };
  }, [folder, goesBelow]);

  const input = useCallback((now: readonly Rule[], { entries }: TidyFiles) => ({ folder, entries, rules: now, now: Date.now(), hasBin, bin, tags: tags.tags, tagsOf: tags.of }), [folder, hasBin, bin, tags]);
  // Typing goes on while very many files are looked at.
  const shownRules = useDeferredValue(rules);
  const fits = useMemo(() => {
    const all = new Map<string, { count: number; first: TidyStep }>();
    for (const step of planTidy(input(shownRules, files ?? NO_FILES))) {
      const known = all.get(step.ruleId);
      if (known) known.count++;
      else all.set(step.ruleId, { count: 1, first: step });
    }
    return all;
  }, [input, shownRules, files]);

  const setRules = (next: (now: Rule[]) => Rule[]) => {
    setProblem('');
    change((now) => ({ rules: next(now.rules) }));
  };
  const add = (more: Rule[], opens = false) => {
    setRemoved(null);
    setHasMore(false);
    setRules((now) => withRules(now, more));
    if (opens) setOpenId(more[0].id);
  };
  const addOwn = () => {
    setIsAsked(false);
    add([newRule()], true);
  };
  // What was opened by a button is where the user goes on.
  useEffect(() => {
    if (openId) body.current?.querySelector<HTMLElement>(`[data-rule="${openId}"] .tidy-edit :is(input, select)`)?.focus();
  }, [openId]);
  useEffect(() => {
    if (isAsked && openId) body.current?.querySelector<HTMLElement>('.tidy-edit :is([aria-invalid], [data-wrong])')?.focus();
  }, [isAsked, openId]);
  const swap = (at: number, by: number) =>
    setRules((now) => {
      const next = [...now];
      [next[at], next[at + by]] = [next[at + by], next[at]];
      return next;
    });

  const preview = async () => {
    const wrong = rules.find((rule) => rule.isOn && !isGood(rule));
    if (wrong) {
      setIsAsked(true);
      setOpenId(wrong.id);
      return setProblem(`The rule “${nameOfRule(wrong, rules.indexOf(wrong))}” is not complete.`);
    }
    if (!rules.some(({ isOn }) => isOn)) return setProblem('Tick at least one rule.');
    const own = ++turn.current;
    setIsBusy(true);
    setProblem('');
    try {
      const now = await readFiles(folder, goesBelow);
      const all = await previewOf(input(rules, now), now);
      if (own !== turn.current) return;
      setFiles(now);
      setLeft(new Set());
      setSteps(all);
      setRemoved(null);
    } catch (cause) {
      if (own === turn.current) setProblem(String(cause));
    }
    if (own === turn.current) setIsBusy(false);
  };
  const back = () => {
    setSteps(null);
    setProblem('');
    // The button that led to the preview is there again after this.
    requestAnimationFrame(() => document.querySelector<HTMLElement>('.tidy [data-preview]')?.focus());
  };
  const chosen = useMemo(() => (steps ?? []).filter(({ entry, problem: reason }) => !reason && !left.has(entry.path)), [steps, left]);
  const run = async () => {
    if (!chosen.length || isBusy) return;
    setIsBusy(true);
    setProblem('');
    try {
      if (await onRun(folder, asked(chosen))) return onClose();
    } catch (cause) {
      setProblem(String(cause));
    }
    setIsBusy(false);
  };
  const toggle = (paths: readonly string[], isOn: boolean) =>
    setLeft((now) => {
      const next = new Set(now);
      for (const path of paths) {
        if (isOn) next.delete(path);
        else next.add(path);
      }
      return next;
    });

  const count = [...fits.values()].reduce((sum, one) => sum + one.count, 0);
  const noun = (all: readonly TidyStep[]) => (all.some(({ entry }) => entry.isFolder) ? 'item' : 'file');
  const wrongSteps = steps?.filter(({ problem: reason }) => reason).length ?? 0;
  const name = nameOf(folder);
  const isShowingMore = hasMore || !rules.length;
  return (
    <Modal className="tidy" label={`Tidy up “${name}”`} onCancel={() => (steps ? back() : onClose())}>
      <div className="modal-inner tidy-inner">
        <header className="modal-head">
          <h1>
            <TidyIcon size={20} /> Tidy up “{name}”
          </h1>
          <button type="button" className="tool" title="Close" aria-label="Close" onClick={onClose}>
            <CloseIcon />
          </button>
        </header>

        {steps ? (
          <>
            <p className="tidy-about">{steps.length ? 'This is what would happen. Untick what should stay as it is. Nothing is replaced, and one undo takes all of it back.' + (isMac && steps.some(({ what }) => what === 'trash') ? ' Only what is in the Trash has to be taken out there.' : '') : 'There is nothing to do: no file fits a rule, or all are where they belong.'}</p>
            {files?.isCut && <p className="tidy-hint">These are only the first {MOST_FILES.toLocaleString('en-US')} files. Tidy up again for the others.</p>}
            {steps.length > 0 && <PreviewTable steps={steps} left={left} tags={tags.tags} onToggle={toggle} />}
          </>
        ) : (
          <div ref={body} className="tidy-body">
            <p className="tidy-about">A rule says which files it is for, and what to do with them. For each file the first rule that fits counts. Nothing happens before you have seen it.</p>
            {rules.length > 0 && (
              <ol className="tidy-rules">
                {rules.map((rule, at) => {
                  const above = coveredBy(rules, at);
                  return (
                    <RuleCard
                      key={rule.id}
                      rule={rule}
                      place={at}
                      count={fits.get(rule.id)?.count ?? 0}
                      example={fits.get(rule.id)?.first}
                      covered={above === null ? undefined : nameOfRule(rules[above], above)}
                      isOpen={openId === rule.id}
                      isAsked={isAsked}
                      tags={tags.tags}
                      hasBin={hasBin}
                      bin={bin}
                      hasItems={rule.tests.some(({ about }) => about === 'folder')}
                      onOpen={() => setOpenId(openId === rule.id ? null : rule.id)}
                      onChange={(next) => {
                        // What is new in a rule is not wrong before it was filled in.
                        if ((next.deed && next.deed.does !== rule.deed.does) || (next.tests && next.tests.map(({ about }) => about).join() !== rule.tests.map(({ about }) => about).join())) setIsAsked(false);
                        setRules((now) => now.map((one) => (one.id === rule.id ? { ...one, ...next } : one)));
                      }}
                      onRemove={() => {
                        setRemoved({ rule, at });
                        setRules((now) => now.filter((one) => one.id !== rule.id));
                      }}
                      onUp={at > 0 ? () => swap(at, -1) : undefined}
                      onDown={at < rules.length - 1 ? () => swap(at, 1) : undefined}
                      onPickFolder={onPickFolder}
                    />
                  );
                })}
              </ol>
            )}
            {removed && (
              <p className="tidy-hint" role="status">
                The rule “{nameOfRule(removed.rule, removed.at)}” is removed.{' '}
                <button
                  type="button"
                  className="link"
                  onClick={() => {
                    setRules((now) => [...now.slice(0, removed.at), removed.rule, ...now.slice(removed.at)]);
                    setRemoved(null);
                  }}
                >
                  Take it back
                </button>
              </p>
            )}
            <div className="tidy-tools">
              <button type="button" className="button" data-first={rules.length ? undefined : true} onClick={addOwn}>
                <PlusIcon size={15} /> New rule
              </button>
              {rules.length > 0 && (
                <button type="button" className="button" aria-expanded={hasMore} onClick={() => setHasMore(!hasMore)}>
                  Ready-made rules
                </button>
              )}
              <label className="tidy-below" title="Folders that the rules made are left alone">
                <input type="checkbox" checked={goesBelow} disabled={!rules.length} onChange={(event) => change(() => ({ goesBelow: event.target.checked }))} /> Also look into the folders in here
              </label>
            </div>
            {goesBelow && rules.length > 0 && <p className="tidy-hint">Files are taken out of their folders, also out of those that belong together, such as a project.</p>}
            {isShowingMore && (
              <section className="tidy-proposals" aria-label="Ready-made rules">
                <h2>{rules.length ? 'Add ready-made rules' : 'Begin with one of these'}</h2>
                <div>
                  {PROPOSALS.map(({ id, label, text, rules: made }) => (
                    <button key={id} type="button" className="tidy-proposal" disabled={id === 'installers' && !hasBin} onClick={() => add(made())}>
                      <strong>{isMac ? label.replace('Recycle Bin', 'Trash') : label}</strong>
                      <span>{id === 'installers' && !hasBin ? `Not here: there is no ${bin} on this drive.` : text}</span>
                    </button>
                  ))}
                </div>
                {others.length > 0 && (
                  <>
                    <h2>Use the rules of…</h2>
                    <div>
                      {others.slice(0, 12).map((one) => (
                        <button key={one.path} type="button" className="tidy-proposal" title={one.path} onClick={() => add(copiesOf(one.rules))}>
                          <strong>
                            <FolderIcon size={15} /> {nameOf(one.path)}
                          </strong>
                          <span>{one.rules.map(nameOfRule).join(', ')}</span>
                        </button>
                      ))}
                    </div>
                  </>
                )}
              </section>
            )}
          </div>
        )}

        {problem && (
          <p className="tidy-wrong tidy-problem" role="alert">
            {problem}
          </p>
        )}
        <footer className="modal-buttons">
          <span className="tidy-sum" role="status">
            {steps ? (
              <>
                {sumOf(chosen, bin)}
                {wrongSteps > 0 && <span className="tidy-wrong">{plural(wrongSteps, 'step')} cannot be done</span>}
              </>
            ) : isFull ? (
              <span className="tidy-wrong">There is no room to keep the rules. They are there until you close this.</span>
            ) : !files && !problem ? (
              'Looking at the files…'
            ) : rules.length ? (
              count ? `${plural(count, 'file')} would be tidied up` : 'No file fits a rule'
            ) : (
              ''
            )}
          </span>
          {steps ? (
            <>
              <button type="button" className="button" onClick={back}>
                <BackIcon size={15} /> Back to the rules
              </button>
              <button type="button" className="button button-main" disabled={!chosen.length || isBusy} onClick={() => void run()}>
                {chosen.length ? `Tidy up ${plural(chosen.length, noun(chosen))}` : 'Tidy up'}
              </button>
            </>
          ) : (
            <>
              <button type="button" className="button" onClick={onClose}>
                Close
              </button>
              <button type="button" className="button button-main" data-preview data-first={rules.length ? true : undefined} disabled={!rules.length || isBusy} onClick={() => void preview()}>
                Preview
              </button>
            </>
          )}
        </footer>
      </div>
    </Modal>
  );
}
