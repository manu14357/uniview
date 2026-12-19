#!/usr/bin/env node
/**
 * Writes rust/assets/presets.txt from `presetShapeDefinitions.xml`, the
 * formulas of the preset shapes in ECMA-376 (part 1, annex D):
 *
 *   node src/renderers/office/drawing/make-presets.mjs presetShapeDefinitions.xml
 *
 * One line per shape: name | adjustments | guides | text rectangle | paths.
 * Guides are numbered (`g0`, `g1`, …) and only those that are used are kept.
 * `rust/src/shape/presets.rs` reads it.
 */
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

const xml = readFileSync(process.argv[2], 'utf8');
const OPS = { '*/': '*', '+-': '+', '+/': '/', '?:': '?' };

const attrs = (tag) => Object.fromEntries([...tag.matchAll(/(\w+)="([^"]*)"/g)].map((m) => [m[1], m[2].trim()]));
const tags = (text, name) => [...text.matchAll(new RegExp(`<${name}\\b([^>]*?)(/>|>([\\s\\S]*?)</${name}>)`, 'g'))];
const part = (text, name) => tags(text, name)[0]?.[3] ?? '';

const lines = [];
const seen = new Set();
for (const [, name, body] of xml.matchAll(/^ {2}<(\w+)>([\s\S]*?)^ {2}<\/\1>/gm)) {
  if (seen.has(name)) continue;
  seen.add(name);
  const guides = (list) => tags(part(body, list), 'gd').map((gd) => attrs(gd[1]));
  const adjust = guides('avLst').map((gd) => `${gd.name}=${gd.fmla.replace(/^val /, '')}`);
  const formulas = guides('gdLst');
  const rect = attrs(tags(body, 'rect')[0]?.[1] ?? '');
  const paths = tags(part(body, 'pathLst'), 'path').map(([, head, , inner = '']) => {
    const { w, h, fill, stroke } = attrs(head);
    const steps = [...inner.matchAll(/<(moveTo|lnTo|arcTo|cubicBezTo|quadBezTo|close)\b([^>]*?)(?:\/>|>([\s\S]*?)<\/\1>)/g)];
    const points = (text = '') => tags(text, 'pt').flatMap((pt) => [attrs(pt[1]).x, attrs(pt[1]).y]);
    const words = steps.map(([, kind, own, text]) => {
      if (kind === 'close') return 'Z';
      if (kind === 'arcTo') {
        const { wR, hR, stAng, swAng } = attrs(own);
        return ['A', wR, hR, stAng, swAng].join(' ');
      }
      return [{ moveTo: 'M', lnTo: 'L', cubicBezTo: 'C', quadBezTo: 'Q' }[kind], ...points(text)].join(' ');
    });
    const options = [
      ...(w ? [`w${w}`] : []),
      ...(h ? [`h${h}`] : []),
      ...(fill && fill !== 'norm' ? [`f${fill}`] : []),
      ...(stroke === 'false' || stroke === '0' ? ['s'] : []),
    ];
    return `${options.join(',')}:${words.join(' ')}`;
  });

  // Number the guides, leaving out those nothing leads to. A name may be given
  // twice: what comes later sees the last one before it.
  const numbered = new Map();
  const kept = [];
  const used = new Set();
  const collect = (text) => text.split(/[\s:,]+/).forEach((word) => used.add(word));
  collect(Object.values(rect).join(' '));
  paths.forEach(collect);
  for (const gd of [...formulas].reverse()) {
    if (!used.has(gd.name)) continue;
    kept.unshift(gd);
    collect(gd.fmla);
  }
  const translate = (text) => text.replace(/[^\s:,]+/g, (word) => (numbered.has(word) ? `g${numbered.get(word)}` : word));
  const written = kept.map((gd, i) => {
    const [op, ...rest] = gd.fmla.split(/\s+/);
    const formula = translate([...(op === 'val' ? [] : [OPS[op] ?? op]), ...rest].join(' '));
    numbered.set(gd.name, i);
    return formula;
  });
  const box = translate([rect.l, rect.t, rect.r, rect.b].join(' '));
  lines.push([name, adjust.join(';'), written.join(';'), box, paths.map(translate).join(';')].join('|'));
}
lines.sort();
const out = resolve(import.meta.dirname, 'rust/assets/presets.txt');
writeFileSync(out, `${lines.join('\n')}\n`);
console.log(`${lines.length} shapes, ${lines.join('\n').length} bytes`);
