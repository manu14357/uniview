import type { CadScene } from './protocol';
import type { CadView } from './CadView';
import { labelsToSvg } from './labels';
import { pictureCanvas } from './pictures';
import { EXPORT_PALETTE } from './palette';
import { dashArray, exportArea, sceneFills, scenePolylines } from './sceneShapes';
import type { CadExportFormat } from '../../core/types';

const fmt = (value: number) => (Math.abs(value) < 1e-9 ? '0' : Number(value.toPrecision(7)).toString());

/** Characters that no XML file may have, however they are written. */
// eslint-disable-next-line no-control-regex
const NOT_XML = /[\0-\x08\x0b\x0c\x0e-\x1f\ufffe\uffff]/g;

/** Vector SVG of the visible drawing, y flipped to SVG's downward axis. */
export function sceneToSvg(scene: CadScene, visible: (layerIndex: number) => boolean): string {
  const [minX, minY, maxX, maxY] = exportArea(scene);
  const width = maxX - minX;
  const height = maxY - minY;
  const parts: string[] = [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${fmt(minX)} ${fmt(-maxY)} ${fmt(width)} ${fmt(height)}" width="${fmt(width)}" height="${fmt(height)}">`,
    `<rect x="${fmt(minX)}" y="${fmt(-maxY)}" width="${fmt(width)}" height="${fmt(height)}" fill="#ffffff"/>`,
    ...scene.pictures.flatMap(({ box, image }) => {
      if (!image) return [];
      const [x0, y0, x1, y1] = box;
      const place = `x="${fmt(x0)}" y="${fmt(-y1)}" width="${fmt(x1 - x0)}" height="${fmt(y1 - y0)}"`;
      return `<image ${place} preserveAspectRatio="none" href="${pictureCanvas(image).toDataURL()}"/>`;
    }),
    '<g transform="scale(1,-1)" fill="none" stroke-linecap="round" stroke-linejoin="round">',
  ];
  const opacity = (name: string, alpha: number) => (alpha < 255 ? ` ${name}="${fmt(alpha / 255)}"` : '');
  const byColor = new Map<string, string[]>();
  for (const tri of sceneFills(scene, visible)) {
    const p = tri.points;
    const d = `M${fmt(p[0])} ${fmt(p[1])}L${fmt(p[2])} ${fmt(p[3])}L${fmt(p[4])} ${fmt(p[5])}Z`;
    const look = `fill="${tri.color}"${opacity('fill-opacity', tri.alpha)}`;
    const list = byColor.get(look) ?? [];
    list.push(d);
    byColor.set(look, list);
  }
  for (const [look, paths] of byColor) parts.push(`<path ${look} stroke="none" d="${paths.join('')}"/>`);
  for (const line of scenePolylines(scene, visible)) {
    const p = line.points;
    let d = `M${fmt(p[0])} ${fmt(p[1])}`;
    for (let i = 2; i < p.length; i += 2) d += `L${fmt(p[i])} ${fmt(p[i + 1])}`;
    const widthPx = line.weight > 0 ? Math.max(1, line.weight * 0.04) : 1;
    const dash = dashArray(scene, line);
    const dashAttr = dash
      ? ` stroke-dasharray="${dash.array.map(fmt).join(' ')}" stroke-dashoffset="${fmt(dash.offset)}"`
      : '';
    parts.push(
      `<path d="${d}" stroke="${line.color}" stroke-width="${fmt(widthPx)}" vector-effect="non-scaling-stroke"${opacity('stroke-opacity', line.alpha)}${dashAttr}/>`,
    );
  }
  const labels = labelsToSvg(scene.labels, visible).replace(NOT_XML, '');
  if (labels) parts.push(labels);
  parts.push('</g></svg>');
  return parts.join('\n');
}

function canvasBlob(canvas: HTMLCanvasElement): Promise<Blob> {
  return new Promise((resolve, reject) =>
    canvas.toBlob((blob) => (blob ? resolve(blob) : reject(new Error('Could not encode the image.'))), 'image/png'),
  );
}

/** Export the active layout of a view. Hidden layers are left out. */
export async function exportDrawing(view: CadView, format: CadExportFormat): Promise<Blob> {
  const scene = view.getScene();
  if (!scene) throw new Error('Nothing to export.');
  const visible = (index: number) => view.isLayerIndexVisible(index);
  if (format === 'svg') {
    return new Blob([sceneToSvg(scene, visible)], { type: 'image/svg+xml' });
  }
  if (format === 'pdf') {
    const { sceneToPdf } = await import('./pdf/scenePdf');
    return sceneToPdf(scene, visible, {
      picture: (width, height) => view.renderImage(width, height, EXPORT_PALETTE),
    });
  }
  const [minX, minY, maxX, maxY] = exportArea(scene);
  const aspect = (maxX - minX) / (maxY - minY);
  const longEdge = 4096;
  const canvas = view.renderImage(
    Math.round(aspect >= 1 ? longEdge : longEdge * aspect),
    Math.round(aspect >= 1 ? longEdge / aspect : longEdge),
    EXPORT_PALETTE,
  );
  return canvasBlob(canvas);
}
