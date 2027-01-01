import { extensionOf } from '../kinds';

/** What a piece of a line is. Anything else has the colour of the text. */
export type Part = 'comment' | 'string' | 'number' | 'word' | 'name';
export interface Token {
  from: number;
  to: number;
  part: Part;
}

interface Language {
  words: ReadonlySet<string>;
  /** Words are the same in large and small letters. */
  isLoose?: boolean;
  /** What begins a comment up to the end of the line. */
  comments: readonly string[];
  /** What can go on over several lines: where it begins and ends. */
  blocks: readonly (readonly [begin: string, end: string, part: Part])[];
  quotes: string;
  /** `G1 X10 Y-2.5`: letters with their numbers. */
  isMachine?: boolean;
}

const C_BLOCK = ['/*', '*/', 'comment'] as const;
const language = (words: string, more: Partial<Language> = {}): Language => ({ words: new Set(words.split(' ')), comments: ['//'], blocks: [C_BLOCK], quotes: '"\'', ...more });

const C_WORDS =
  'if else for while do switch case default break continue return struct enum union typedef static const extern void int char short long float double unsigned signed sizeof goto inline volatile auto register bool true false nullptr NULL class public private protected virtual override template typename namespace using new delete this throw try catch operator friend explicit constexpr final abstract';
const SCRIPT_WORDS =
  'if else for while do switch case default break continue return function const let var class extends implements interface type enum import export from as new delete this super throw try catch finally typeof instanceof in of async await yield static public private protected readonly declare namespace abstract keyof satisfies void null undefined true false';
const HASH = { comments: ['#'], blocks: [] };

const C = language(C_WORDS);
const SCRIPT = language(SCRIPT_WORDS, { blocks: [C_BLOCK, ['`', '`', 'string']] });
const PYTHON = language(
  'and as assert async await break class continue def del elif else except finally for from global if import in is lambda match nonlocal not or pass raise return try while with yield True False None self',
  { comments: ['#'], blocks: [['"""', '"""', 'string'], ["'''", "'''", 'string']] },
);
const JAVA = language(
  'abstract as boolean break byte case catch char class const continue data decimal def default do double else enum extends final finally float for foreach fun get if implements import in instanceof int interface internal is let lock long namespace new null object open operator out override package private protected public readonly record ref return sealed set short static string struct super switch this throw throws trait try typeof using val var virtual void when where while with yield true false async await func guard protocol extension init self nil mixin late required',
);
const RUST = language('as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while', { quotes: '"' });
const GO = language('break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var nil true false', { blocks: [C_BLOCK, ['`', '`', 'string']] });
const SHELL = language('if then else elif fi for while until do done case esac function in return exit local export readonly set unset source echo cd shift break continue true false', HASH);
const POWER = language('if else elseif for foreach while do until switch function param begin process end return break continue try catch finally throw in filter class enum using true false null', { isLoose: true, comments: ['#'], blocks: [['<#', '#>', 'comment']] });
const BATCH = language('if else for in do goto call echo set setlocal endlocal exit rem not exist defined errorlevel pause shift start cd copy move del mkdir rmdir', { isLoose: true, comments: ['::', 'rem '], blocks: [], quotes: '"' });
const SQL = language(
  'select from where and or not in is null insert into values update set delete create alter drop table view index primary key foreign references join left right inner outer full on as group by order having limit offset union all distinct case when then else end begin commit rollback declare exists between like asc desc default constraint unique with',
  { isLoose: true, comments: ['--'] },
);
const LUA = language('and break do else elseif end false for function goto if in local nil not or repeat return then true until while', { comments: ['--'], blocks: [['--[[', ']]', 'comment'], ['[[', ']]', 'string']] });
const RUBY = language('alias and begin break case class def defined do else elsif end ensure false for if in module next nil not or redo require rescue retry return self super then true undef unless until when while yield', HASH);
const PHP = language(`${SCRIPT_WORDS} echo foreach elseif endif endforeach array use require require_once include isset unset fn global`, { comments: ['//', '#'] });
const MATLAB = language('break case catch classdef continue else elseif end for function global if methods otherwise parfor persistent properties return switch try while true false', { comments: ['%'], blocks: [], quotes: '"' });
const LISP = language('defun setq if cond progn while repeat foreach lambda and or not let defvar defmacro quote car cdr cons list nil t command getvar setvar', { isLoose: true, comments: [';'], blocks: [[';|', '|;', 'comment']], quotes: '"' });
const BASIC = language(
  'sub function end if then else elseif for next each to step while wend do loop until select case dim as set let new public private const byval byref return exit class module imports property get true false nothing and or not integer string double boolean program begin var procedure',
  { isLoose: true, comments: ["'"], blocks: [], quotes: '"' },
);
const STYLES = language('important media supports import keyframes layer container from to auto none inherit initial unset', { quotes: '"\'' });
const MARKUP = language('script template style', { comments: [], blocks: [['<!--', '-->', 'comment'], C_BLOCK] });
const LISTS = language('true false null yes no on off', { comments: ['#', ';'], blocks: [] });
const DATA = language('true false null', { comments: ['//'] });
const MACHINE = language('if then else endif goto gotof gotob while do end endwhile for endfor def proc repeat until call msg', { isLoose: true, comments: [';'], blocks: [], quotes: '"', isMachine: true });
/** Nothing in it is known: only numbers and words in quotes. */
const PLAIN = language('', { comments: [], blocks: [], quotes: '' });

const LANGUAGES: [endings: string, language: Language][] = [
  ['c h cc cpp cxx hh hpp hxx ino glsl hlsl wgsl scad proto', C],
  ['js mjs cjs jsx ts mts cts tsx vue svelte', SCRIPT],
  ['py pyw', PYTHON],
  ['cs java kt kts scala swift dart zig gradle', JAVA],
  ['rs', RUST],
  ['go', GO],
  ['sh bash zsh fish mk makefile dockerfile containerfile jenkinsfile justfile cmake pl pm r jl ex exs env', SHELL],
  ['ps1 psm1', POWER],
  ['bat cmd', BATCH],
  ['sql', SQL],
  ['lua hs', LUA],
  ['rb gemfile rakefile vagrantfile brewfile', RUBY],
  ['php', PHP],
  ['m', MATLAB],
  ['lsp lisp clj dcl', LISP],
  ['vb vbs bas pas f90', BASIC],
  ['css scss sass less', STYLES],
  ['csproj vcxproj plist xaml xsd xsl xml htm html xhtml', MARKUP],
  ['toml properties reg inf ini cfg conf config yml yaml editorconfig gitignore gitattributes gitmodules dockerignore npmrc', LISTS],
  ['json jsonc json5 jsonl ndjson graphql', DATA],
  ['nc gcode cnc tap mpf ngc', MACHINE],
];
const BY_ENDING = new Map(LANGUAGES.flatMap(([endings, own]) => endings.split(' ').map((ending) => [ending, own] as const)));

export type Colours = (line: string, state: number) => { tokens: Token[]; state: number };

const NUMBER = /(?:0[xX][\da-fA-F_]+|0[bB][01_]+|\d[\d_]*(?:\.\d+)?(?:[eE][+-]?\d+)?|\.\d+)[a-zA-Z%]*/y;
const WORD = /[\p{L}_$@][\p{L}\p{N}_$]*/uy;
/** A letter with its number, which can also be a place where a number is kept: `X#101`, `R1=5`. */
const ADDRESS = /([a-zA-Z])([+-]?(?:\d+\.?\d*|\.\d+))/y;

function matchAt(pattern: RegExp, line: string, at: number): RegExpExecArray | null {
  pattern.lastIndex = at;
  return pattern.exec(line);
}

/**
 * Colours one line after another. `state` is 0 at the start, and then what the
 * line before gave: a comment can go on over many lines.
 */
export function coloursOf(name: string): Colours {
  const own = BY_ENDING.get(extensionOf(name)) ?? BY_ENDING.get(name.toLowerCase().split('.')[0]) ?? PLAIN;
  const { words, isLoose, comments, blocks, quotes, isMachine } = own;
  return (line, before) => {
    const tokens: Token[] = [];
    let state = before;
    let at = 0;
    const take = (to: number, part: Part) => {
      if (to > at) tokens.push({ from: at, to, part });
      at = to;
    };
    while (at < line.length) {
      if (state > 0) {
        const [, end, part] = blocks[state - 1];
        const found = line.indexOf(end, at);
        if (found < 0) {
          take(line.length, part);
          break;
        }
        take(found + end.length, part);
        state = 0;
        continue;
      }
      const letter = line[at];
      const block = blocks.findIndex(([begin]) => line.startsWith(begin, at));
      if (block >= 0) {
        const [begin, end, part] = blocks[block];
        const found = line.indexOf(end, at + begin.length);
        if (found < 0) state = block + 1;
        take(found < 0 ? line.length : found + end.length, part);
        continue;
      }
      if (comments.some((begin) => (isLoose ? line.slice(at, at + begin.length).toLowerCase() === begin : line.startsWith(begin, at)))) {
        take(line.length, 'comment');
        break;
      }
      if (isMachine && letter === '(') {
        const end = line.indexOf(')', at);
        // Newer programs also calculate in brackets: `R1=(R2+5)`.
        const isFormula = line[at - 1] === '=' || /[+\-*/=]\s*$/.test(line.slice(0, at));
        if (!isFormula) {
          take(end < 0 ? line.length : end + 1, 'comment');
          continue;
        }
      }
      if (quotes.includes(letter)) {
        let end = at + 1;
        while (end < line.length && line[end] !== letter) end += line[end] === '\\' ? 2 : 1;
        take(Math.min(end + 1, line.length), 'string');
        continue;
      }
      if (isMachine) {
        const address = matchAt(ADDRESS, line, at);
        // Not the end of a word such as `END1`.
        if (address && !/[a-z_]/i.test(line[at - 1] ?? '')) {
          const kind = letter.toUpperCase();
          if (kind === 'N') take(at + address[0].length, 'comment');
          else if ('GMT'.includes(kind)) take(at + address[0].length, 'word');
          else {
            take(at + 1, 'name');
            take(at + address[2].length, 'number');
          }
          continue;
        }
      }
      const number = matchAt(NUMBER, line, at);
      if (number) {
        take(at + number[0].length, 'number');
        continue;
      }
      const word = matchAt(WORD, line, at);
      if (word) {
        const end = at + word[0].length;
        if (words.has(isLoose ? word[0].toLowerCase() : word[0])) take(end, 'word');
        else at = end;
        continue;
      }
      at++;
    }
    return { tokens, state };
  };
}

/** One piece of a row: its letters, what they are, and whether they were looked for. */
export interface Piece {
  text: string;
  part?: Part;
  /** The number of the place that was found. */
  found?: number;
}

/** The letters from `from` to `to` in pieces that each look the same. */
export function piecesOf(line: string, from: number, to: number, tokens: readonly Token[], marks: readonly { from: number; to: number; found: number }[] = []): Piece[] {
  const edges = new Set([from, to]);
  for (const { from: start, to: end } of [...tokens, ...marks]) {
    if (start > from && start < to) edges.add(start);
    if (end > from && end < to) edges.add(end);
  }
  const places = [...edges].sort((a, b) => a - b);
  const pieces: Piece[] = [];
  let token = 0;
  for (let i = 0; i + 1 < places.length; i++) {
    const start = places[i];
    while (token < tokens.length && tokens[token].to <= start) token++;
    const part = tokens[token]?.from <= start ? tokens[token].part : undefined;
    pieces.push({ text: line.slice(start, places[i + 1]), part, found: marks.find((mark) => mark.from <= start && mark.to > start)?.found });
  }
  return pieces;
}
