import { rgba } from './colors';
import { makeCanvas, type Context2D } from './surface';

/** Sizes are in the units of the list; see the table in `list.rs`. */
export type LayerEffect =
  | {
      kind: 'shadow';
      color: number;
      blur: number;
      dx: number;
      dy: number;
      scaleX: number;
      scaleY: number;
    }
  | { kind: 'inner-shadow'; color: number; blur: number; dx: number; dy: number }
  | { kind: 'glow'; color: number; radius: number }
  | { kind: 'soft-edge'; radius: number }
  | {
      kind: 'reflection';
      from: number;
      to: number;
      distance: number;
      length: number;
      blur: number;
    };

export function readLayerEffects(
  words: Uint32Array,
  floats: Float32Array,
  at: number,
  end: number,
): LayerEffect[] {
  const effects: LayerEffect[] = [];
  for (; at + 7 <= end; at += 7) {
    const color = words[at + 1];
    const [a, b, c, d, e] = floats.subarray(at + 2, at + 7);
    if (words[at] === 0)
      effects.push({ kind: 'shadow', color, blur: a, dx: b, dy: c, scaleX: d, scaleY: e });
    else if (words[at] === 1) effects.push({ kind: 'inner-shadow', color, blur: a, dx: b, dy: c });
    else if (words[at] === 2) effects.push({ kind: 'glow', color, radius: a });
    else if (words[at] === 3) effects.push({ kind: 'soft-edge', radius: a });
    else if (words[at] === 4)
      effects.push({ kind: 'reflection', from: a, to: b, distance: c, length: d, blur: e });
  }
  return effects;
}

/** How far from the shape its effects can still be seen. */
export function reachOf(effects: LayerEffect[]): number {
  return effects.reduce((most, effect) => {
    if (effect.kind === 'shadow') {
      return Math.max(most, effect.blur * 2 + Math.max(Math.abs(effect.dx), Math.abs(effect.dy)));
    }
    if (effect.kind === 'glow') return Math.max(most, effect.radius * 2);
    return most;
  }, 0);
}

/** Put a painted layer with its effects onto what it belongs to. */
export function composeLayer(
  parent: Context2D,
  layer: Context2D,
  left: number,
  top: number,
  opacity: number,
  scale: number,
  effects: LayerEffect[],
): void {
  parent.save();
  parent.setTransform(1, 0, 0, 1, 0, 0);
  parent.globalAlpha *= opacity;
  for (const effect of effects)
    if (effect.kind === 'soft-edge') softenEdges(layer, effect.radius * scale);
  for (const effect of effects) {
    if (effect.kind === 'reflection') reflect(parent, layer, left, top, scale, effect);
    else if (effect.kind === 'shadow') {
      const { color, blur, dx, dy, scaleX, scaleY } = effect;
      castShadow(
        parent,
        layer,
        left + dx * scale,
        top + dy * scale,
        color,
        blur * scale,
        scaleX,
        scaleY,
      );
    } else if (effect.kind === 'glow') {
      // Twice: a single blur is too faint next to the shape.
      for (let i = 0; i < 2; i++)
        castShadow(parent, layer, left, top, effect.color, effect.radius * 1.5 * scale);
    }
  }
  parent.drawImage(layer.canvas, left, top);
  for (const effect of effects) {
    if (effect.kind === 'inner-shadow') {
      const inside = innerShadow(
        layer,
        effect.color,
        effect.blur * scale,
        effect.dx * scale,
        effect.dy * scale,
      );
      if (inside) parent.drawImage(inside.canvas, left, top);
    }
  }
  parent.restore();
}

/**
 * Paint only the blurred outline of `layer`, in one colour. A canvas paints
 * shadows below their cause, so the cause is moved out of sight.
 */
function castShadow(
  target: Context2D,
  layer: Context2D,
  x: number,
  y: number,
  color: number,
  blur: number,
  scaleX = 1,
  scaleY = 1,
) {
  const { width, height } = layer.canvas;
  const away = target.canvas.width + width * Math.abs(scaleX) + 2 * blur + Math.abs(x) + 10;
  target.save();
  target.shadowColor = rgba(color);
  target.shadowBlur = blur;
  target.shadowOffsetX = away;
  target.translate(x - away, y);
  if (scaleX !== 1 || scaleY !== 1) {
    // A larger shadow grows upwards from the foot of the shape.
    target.translate((width * (1 - scaleX)) / 2, height * (1 - scaleY));
    target.scale(scaleX, scaleY);
  }
  target.drawImage(layer.canvas, 0, 0);
  target.restore();
}

/** Everything around the shape in `layer`, `margin` wider than it. */
function around(layer: Context2D, margin: number, color: string): Context2D | null {
  const inverse = makeCanvas(layer.canvas.width + 2 * margin, layer.canvas.height + 2 * margin);
  if (!inverse) return null;
  inverse.fillStyle = color;
  inverse.fillRect(0, 0, inverse.canvas.width, inverse.canvas.height);
  inverse.globalCompositeOperation = 'destination-out';
  inverse.drawImage(layer.canvas, margin, margin);
  return inverse;
}

function softenEdges(layer: Context2D, radius: number) {
  const margin = Math.ceil(radius * 2);
  const outside = around(layer, margin, '#000');
  if (!outside) return;
  layer.save();
  layer.setTransform(1, 0, 0, 1, 0, 0);
  layer.globalCompositeOperation = 'destination-out';
  for (let i = 0; i < 2; i++) castShadow(layer, outside, -margin, -margin, 0x000000ff, radius);
  layer.restore();
}

function innerShadow(
  layer: Context2D,
  color: number,
  blur: number,
  dx: number,
  dy: number,
): Context2D | null {
  const { width, height } = layer.canvas;
  const margin = Math.ceil(blur * 2 + Math.max(Math.abs(dx), Math.abs(dy)));
  const outside = around(layer, margin, '#000');
  const inside = makeCanvas(width, height);
  if (!outside || !inside) return null;
  castShadow(inside, outside, dx - margin, dy - margin, color, blur);
  inside.globalCompositeOperation = 'destination-in';
  inside.drawImage(layer.canvas, 0, 0);
  return inside;
}

function reflect(
  parent: Context2D,
  layer: Context2D,
  left: number,
  top: number,
  scale: number,
  { from, to, distance, length, blur }: Extract<LayerEffect, { kind: 'reflection' }>,
) {
  const { width, height } = layer.canvas;
  const mirrored = makeCanvas(width, height);
  if (!mirrored || length <= 0) return;
  // Safari has no `filter` here: its reflection is sharp.
  mirrored.save();
  mirrored.transform(1, 0, 0, -1, 0, height);
  if (blur * scale > 1 && 'filter' in mirrored) mirrored.filter = `blur(${(blur * scale) / 2}px)`;
  mirrored.drawImage(layer.canvas, 0, 0);
  mirrored.restore();
  const fade = mirrored.createLinearGradient(0, 0, 0, height * length);
  fade.addColorStop(0, `rgba(0,0,0,${from})`);
  fade.addColorStop(1, `rgba(0,0,0,${to})`);
  mirrored.globalCompositeOperation = 'destination-in';
  mirrored.fillStyle = fade;
  mirrored.fillRect(0, 0, width, height);
  if (to === 0 || length < 1) mirrored.clearRect(0, height * length, width, height);
  parent.drawImage(mirrored.canvas, left, top + height - 4 + distance * scale);
}
