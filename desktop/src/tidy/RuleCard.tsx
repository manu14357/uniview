import { useId, useState } from 'react';
import { PlusIcon } from '../around/icons';
import { CloseIcon, FolderIcon, ForwardIcon, UpIcon } from '../icons';
import { plural } from '../state/formats';
import type { RenameRule } from '../state/names';
import { Dot } from '../tags/TagDots';
import type { Tag } from '../tags/tags';
import { BinIcon } from './icons';
import { PieceField } from './PieceField';
import type { TidyStep } from './plan';
import { nameOfRule, newDeed, newTest, problemsOf, SIZE_UNITS, TEMPLATE_PIECES, TIDY_KINDS, wordsOf, type About, type Deed, type Problem, type Rule, type SizeUnit, type Test } from './rules';

const ABOUT: readonly (readonly [about: About, label: string])[] = [
  ['ending', 'the ending'],
  ['kind', 'the kind'],
  ['name', 'the name'],
  ['size', 'the size'],
  ['changed', 'the last change'],
  ['created', 'the day it was made'],
  ['folder', 'it is a folder'],
];
const NAME_PIECES = [
  ['{name}', 'The name it has now'],
  ['{number}', 'A number that counts up'],
  ['{date}', 'The day it was last changed'],
  ['{ext}', 'The ending, without its dot'],
] as const;

interface RuleCardProps {
  rule: Rule;
  place: number;
  count: number;
  isOpen: boolean;
  /** Also tells what is not filled in yet. */
  isAsked: boolean;
  /** What would happen to the first file that it takes. */
  example?: TidyStep;
  /** The name of the rule above that leaves nothing for this one. */
  covered?: string;
  tags: readonly Tag[];
  hasBin: boolean;
  bin: string;
  hasItems: boolean;
  onOpen: () => void;
  onChange: (change: Partial<Rule>) => void;
  onRemove: () => void;
  /** Missing where it is the first or the last. */
  onUp?: () => void;
  onDown?: () => void;
  onPickFolder: () => Promise<string | null>;
}

/** A whole number. What is typed can be empty for a moment. */
function Amount({ label, value, isWrong, describedBy, least, most, onChange }: { label: string; value: number; isWrong?: boolean; describedBy?: string; least: number; most: number; onChange: (value: number) => void }) {
  const [text, setText] = useState(String(value));
  return (
    <input
      className="tidy-amount"
      type="number"
      aria-label={label}
      aria-invalid={isWrong || undefined}
      aria-describedby={describedBy}
      min={least}
      max={most}
      value={text}
      onChange={(event) => {
        setText(event.target.value);
        // An empty field is told at the field, and is not the number before.
        onChange(event.target.value.trim() === '' ? 0 : Number(event.target.value));
      }}
    />
  );
}

function TestFields({ test, isWrong, describedBy, onChange }: { test: Test; isWrong: boolean; describedBy?: string; onChange: (test: Test) => void }) {
  const field = { 'aria-invalid': isWrong || undefined, 'aria-describedby': describedBy, spellCheck: false, autoComplete: 'off' } as const;
  switch (test.about) {
    case 'name':
      return (
        <>
          <select aria-label="How the name fits" value={test.how} onChange={(event) => onChange({ ...test, how: event.target.value as typeof test.how })}>
            <option value="contains">has in it</option>
            <option value="begins">begins with</option>
            <option value="ends">ends with</option>
            <option value="pattern">looks like</option>
          </select>
          <input {...field} className="tidy-text" type="text" aria-label="Part of the name" value={test.text} placeholder={test.how === 'pattern' ? 'IMG_*.jpg' : 'invoice'} title={test.how === 'pattern' ? '* stands for any letters, ? for one' : undefined} onChange={(event) => onChange({ ...test, text: event.target.value })} />
        </>
      );
    case 'ending':
      return (
        <>
          <span>is one of</span>
          <input {...field} className="tidy-text" type="text" aria-label="Endings" value={test.text} placeholder="pdf, docx" onChange={(event) => onChange({ ...test, text: event.target.value })} />
        </>
      );
    case 'kind':
      return (
        <>
          <span>is one of</span>
          <div className="tidy-kinds" role="group" aria-label="Kinds" aria-describedby={describedBy}>
            {TIDY_KINDS.map(([kind, label]) => {
              const isOn = test.kinds.includes(kind);
              return (
                <button key={kind} type="button" className="tidy-kind" aria-pressed={isOn} data-wrong={isWrong || undefined} onClick={() => onChange({ ...test, kinds: isOn ? test.kinds.filter((one) => one !== kind) : [...test.kinds, kind] })}>
                  {label}
                </button>
              );
            })}
          </div>
        </>
      );
    case 'size':
      return (
        <>
          <select aria-label="Larger or smaller" value={test.how} onChange={(event) => onChange({ ...test, how: event.target.value as typeof test.how })}>
            <option value="larger">is larger than</option>
            <option value="smaller">is smaller than</option>
          </select>
          <Amount label="Size" value={test.amount} isWrong={isWrong} describedBy={describedBy} least={1} most={1_000_000} onChange={(amount) => onChange({ ...test, amount })} />
          <select aria-label="Unit" value={test.unit} onChange={(event) => onChange({ ...test, unit: event.target.value as SizeUnit })}>
            {Object.keys(SIZE_UNITS).map((unit) => (
              <option key={unit}>{unit}</option>
            ))}
          </select>
        </>
      );
    case 'changed':
    case 'created':
      return (
        <>
          <select aria-label="Before or within" value={test.how} onChange={(event) => onChange({ ...test, how: event.target.value as typeof test.how })}>
            <option value="before">was more than</option>
            <option value="within">was within the last</option>
          </select>
          <Amount label="Days" value={test.days} isWrong={isWrong} describedBy={describedBy} least={1} most={36_500} onChange={(days) => onChange({ ...test, days })} />
          <span>{test.how === 'before' ? 'days ago' : 'days'}</span>
        </>
      );
    case 'folder':
      return null;
  }
}

function RenameFields({ rule, id, problem, describedBy, onChange }: { rule: RenameRule; id: string; problem: boolean; describedBy?: string; onChange: (change: Partial<RenameRule>) => void }) {
  return (
    <div className="tidy-rename">
      <label htmlFor={`${id}-name`}>New name</label>
      <PieceField id={`${id}-name`} label="New name" value={rule.pattern} pieces={NAME_PIECES} placeholder="Empty: the name stays" isWrong={problem} describedBy={describedBy} onChange={(pattern) => onChange({ pattern })} />
      <label htmlFor={`${id}-find`}>Find</label>
      <div className="tidy-row">
        <input id={`${id}-find`} className="tidy-text" type="text" value={rule.find} spellCheck={false} autoComplete="off" onChange={(event) => onChange({ find: event.target.value })} />
        <label htmlFor={`${id}-replace`}>and replace it with</label>
        <input id={`${id}-replace`} className="tidy-text" type="text" value={rule.replace} placeholder="Nothing" spellCheck={false} autoComplete="off" onChange={(event) => onChange({ replace: event.target.value })} />
      </div>
      <label htmlFor={`${id}-letters`}>Letters</label>
      <div className="tidy-row">
        <select id={`${id}-letters`} value={rule.letters} onChange={(event) => onChange({ letters: event.target.value as RenameRule['letters'] })}>
          <option value="keep">As they are</option>
          <option value="lower">all small</option>
          <option value="upper">ALL LARGE</option>
          <option value="words">Each Word</option>
        </select>
        {/\{number\}/i.test(rule.pattern) && (
          <>
            <span>First number</span>
            <Amount label="First number" value={rule.start} least={0} most={999_999_999} onChange={(start) => onChange({ start: Math.max(0, Math.trunc(start) || 0) })} />
          </>
        )}
      </div>
    </div>
  );
}

/** One rule: a sentence that can be read, and opens to be changed. */
export function RuleCard({ rule, place, count, isOpen, isAsked, example, covered, tags, hasBin, bin, hasItems, onOpen, onChange, onRemove, onUp, onDown, onPickFolder }: RuleCardProps) {
  const id = useId();
  const name = nameOfRule(rule, place);
  const problems = problemsOf(rule);
  const isShown = (problem?: Problem | null): problem is Problem => !!problem && (isAsked || !problem.isMissing);
  const { deed } = rule;
  const deedProblem = isShown(problems.deed) ? problems.deed : null;
  const isIncomplete = problems.tests.size > 0 || problems.deed !== null;
  const setTest = (at: number, test: Test) => onChange({ tests: rule.tests.map((one, i) => (i === at ? test : one)) });
  const wrong = (key: string, problem: Problem) => (
    <p id={key} className="tidy-wrong">
      {problem.text}
    </p>
  );
  const deedId = `${id}-deed-problem`;
  const noun = hasItems ? 'item' : 'file';
  return (
    <li className="tidy-rule" data-off={!rule.isOn || undefined} data-rule={rule.id}>
      <div className="tidy-rule-head">
        <input type="checkbox" aria-label={`Use the rule “${name}”`} title="Use this rule" checked={rule.isOn} onChange={(event) => onChange({ isOn: event.target.checked })} />
        <button type="button" className="tidy-rule-open" aria-expanded={isOpen} onClick={onOpen}>
          <span className="tidy-rule-arrow">
            <ForwardIcon size={14} />
          </span>
          <span className="tidy-rule-words">
            <strong>{name}</strong>
            <span>{wordsOf(rule, tags, bin)}</span>
          </span>
        </button>
        {rule.isOn && (
          <span className="tidy-count" data-none={!count || undefined}>
            {isIncomplete ? 'not complete' : plural(count, noun)}
          </span>
        )}
        <span className="tidy-rule-tools">
          <button type="button" className="tool" title="Move up: the first rule that fits wins" aria-label={`Move “${name}” up`} disabled={!onUp} onClick={onUp}>
            <UpIcon size={15} />
          </button>
          <button type="button" className="tool tidy-down" title="Move down" aria-label={`Move “${name}” down`} disabled={!onDown} onClick={onDown}>
            <UpIcon size={15} />
          </button>
          <button type="button" className="tool" title="Remove this rule" aria-label={`Remove the rule “${name}”`} onClick={onRemove}>
            <BinIcon size={16} />
          </button>
        </span>
      </div>
      {covered && rule.isOn && <p className="tidy-hint">The rule “{covered}” above fits every file, so nothing is left for this one. Move this one up.</p>}
      {deed.does === 'trash' && !hasBin && rule.isOn && <p className="tidy-hint">There is no {bin} on this drive, so this rule does nothing here.</p>}

      {isOpen && (
        <div className="tidy-edit">
          <label className="tidy-row tidy-name">
            <span>Name of the rule</span>
            <input className="tidy-text" type="text" value={rule.name} maxLength={80} placeholder={name} spellCheck={false} autoComplete="off" onChange={(event) => onChange({ name: event.target.value })} />
          </label>

          {rule.tests.length === 0 && (
            <div className="tidy-row">
              <b>Every file</b>
              <span className="tidy-muted">This rule has no condition.</span>
            </div>
          )}
          {rule.tests.map((test, at) => {
            const problem = problems.tests.get(at);
            const problemId = `${id}-test-${at}`;
            const hasProblem = isShown(problem);
            return (
              // Nothing in a row but its place tells it from another one; its fields follow what it is about.
              <div key={`${at} ${test.about} ${rule.tests.length}`} className="tidy-test">
                <div className="tidy-row">
                  {at === 0 ? (
                    <b>If</b>
                  ) : at === 1 ? (
                    <select className="tidy-match" aria-label="Whether all conditions have to fit, or one of them" value={rule.match} onChange={(event) => onChange({ match: event.target.value as Rule['match'] })}>
                      <option value="all">and</option>
                      <option value="any">or</option>
                    </select>
                  ) : (
                    <b>{rule.match === 'all' ? 'and' : 'or'}</b>
                  )}
                  <select aria-label="What to look at" value={test.about} onChange={(event) => setTest(at, newTest(event.target.value as About))}>
                    {ABOUT.map(([about, label]) => (
                      <option key={about} value={about}>
                        {label}
                      </option>
                    ))}
                  </select>
                  <TestFields test={test} isWrong={hasProblem} describedBy={hasProblem ? problemId : undefined} onChange={(next) => setTest(at, next)} />
                  <button type="button" className="tool tidy-remove" title="Remove this condition" aria-label="Remove this condition" onClick={() => onChange({ tests: rule.tests.filter((_, i) => i !== at) })}>
                    <CloseIcon size={14} />
                  </button>
                </div>
                {hasProblem && wrong(problemId, problem)}
              </div>
            );
          })}
          <div>
            <button type="button" className="link tidy-add" onClick={() => onChange({ tests: [...rule.tests, newTest(rule.tests.length ? 'name' : 'ending')] })}>
              <PlusIcon size={14} /> Add a condition
            </button>
          </div>

          <div className="tidy-test">
            <div className="tidy-row">
              <b>then</b>
              <select aria-label="What to do" value={deed.does} onChange={(event) => onChange({ deed: newDeed(event.target.value as Deed['does']) })}>
                <option value="sort">move it to a folder in here</option>
                <option value="move">move it to another folder</option>
                <option value="rename">give it another name</option>
                <option value="tag">give it a tag</option>
                <option value="trash" disabled={!hasBin && deed.does !== 'trash'}>
                  {hasBin ? `move it to the ${bin}` : `move it to the ${bin} (not on this drive)`}
                </option>
              </select>
              {deed.does === 'sort' && <PieceField id={`${id}-template`} label="Folder, such as Documents/{year}" value={deed.template} pieces={TEMPLATE_PIECES} placeholder="Documents/{year}" isWrong={deedProblem !== null} describedBy={deedProblem ? deedId : undefined} onChange={(template) => onChange({ deed: { does: 'sort', template } })} />}
              {deed.does === 'move' && (
                <>
                  <span className="tidy-path" title={deed.path}>
                    {deed.path || 'No folder chosen'}
                  </span>
                  <button type="button" className="button" aria-describedby={deedProblem ? deedId : undefined} data-wrong={deedProblem ? true : undefined} onClick={() => void onPickFolder().then((path) => path && onChange({ deed: { does: 'move', path } }))}>
                    <FolderIcon size={15} /> Choose…
                  </button>
                </>
              )}
              {deed.does === 'tag' && (
                <>
                  <Dot color={tags.find((tag) => tag.id === deed.tag)?.color ?? 'var(--border-strong)'} />
                  <select aria-label="Tag" value={deed.tag} onChange={(event) => onChange({ deed: { does: 'tag', tag: event.target.value } })}>
                    {tags.map((tag) => (
                      <option key={tag.id} value={tag.id}>
                        {tag.name}
                      </option>
                    ))}
                  </select>
                </>
              )}
            </div>
            {deed.does === 'rename' && <RenameFields id={id} rule={deed.rule} problem={deedProblem !== null} describedBy={deedProblem ? deedId : undefined} onChange={(change) => onChange({ deed: { does: 'rename', rule: { ...deed.rule, ...change } } })} />}
            {deedProblem && wrong(deedId, deedProblem)}
            {example && !deedProblem && (example.what === 'move' || example.what === 'rename') && (
              <p className="tidy-muted tidy-example">
                For example: {example.entry.name} → {example.what === 'move' ? example.shown : (example.newName ?? example.shown)}
              </p>
            )}
          </div>
        </div>
      )}
    </li>
  );
}
