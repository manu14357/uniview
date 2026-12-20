import { labelMatrix, labelRgb } from '../labels';
import { pictureCanvas } from '../pictures';
import type { CadScene } from '../protocol';
import { dashArray, exportArea, sceneFills, scenePolylines, scenePoints, type Polyline } from '../sceneShapes';
import { browserGlyphs, type GlyphReader } from './glyphOutline';
import { PdfFile } from './pdfFile';
import { PdfFonts } from './pdfFonts';
import { addPicture } from './pdfImage';
import { PdfPage, UNITS } from './pdfPage';
import { simplifyLine } from './simplify';

/** Above this the lines need more memory than a tab may have, and a picture has to do. */
const MAX_SEGMENTS = 10_000_000;
/** Longest side of that picture in pixels. */
const PICTURE_SIZE = 7000;

/** A3 sheet, margin, thinnest line and size of a point object, in millimetres. */
const LONG_SIDE = 420;
const SHORT_SIDE = 297;
const MARGIN = 8;
const THINNEST = 0.1;
const DOT = 0.4;
/**
 * How far a line may be off. The engine cuts curves fine enough to zoom into
 * them; on paper that is many points in the width of a line, slow to draw.
 */
const OFF = 0.005;
/** A gap this much wider than the line is too fine to see, and slow to draw. */
const FINE_GAP = 0.05;

const POINTS_PER_MM = 72 / 25.4;
const MM = POINTS_PER_MM * UNITS;

interface Options {
  /** Draws the whole drawing as a picture, for one too big for lines. */
  picture: (width: number, height: number) => HTMLCanvasElement;
  /** Gives the shapes of text the engine leaves to the browser. */
  glyphs?: GlyphReader;
}

/** The visible drawing on an A3 page, as lines and text. Hidden layers are left out. */
export async function sceneToPdf(
  scene: CadScene,
  visible: (layerIndex: number) => boolean,
  { picture, glyphs }: Options,
): Promise<Blob> {
  const [minX, minY, maxX, maxY] = exportArea(scene);
  const width = maxX - minX;
  const height = maxY - minY;
  const landscape = width >= height;
  const [pageWidth, pageHeight] = landscape ? [LONG_SIDE, SHORT_SIDE] : [SHORT_SIDE, LONG_SIDE];
  /** Page units for a unit of the drawing. */
  const scale = Math.min((pageWidth - 2 * MARGIN) / width, (pageHeight - 2 * MARGIN) / height) * MM;
  const left = (pageWidth * MM - width * scale) / 2;
  const bottom = (pageHeight * MM - height * scale) / 2;

  const file = new PdfFile();
  const page = new PdfPage(pageWidth * POINTS_PER_MM, pageHeight * POINTS_PER_MM);
  // The shapes are needed only if there are labels, and so is a canvas.
  const fonts = new PdfFonts(glyphs ?? lazy(browserGlyphs));

  if (scene.segmentCount > MAX_SEGMENTS) {
    const longest = Math.max(width, height);
    const canvas = picture(Math.round((PICTURE_SIZE * width) / longest), Math.round((PICTURE_SIZE * height) / longest));
    page.image(await addPicture(file, canvas), left, bottom, width * scale, height * scale);
  } else {
    if (scene.paper) {
      // Room for lines that run along the edge of the sheet.
      const edge = 0.5 * MM;
      page.clip(left - edge, bottom - edge, width * scale + 2 * edge, height * scale + 2 * edge);
    }
    const [startX, startY] = [left - minX * scale, bottom - minY * scale];
    for (const { box, image } of scene.pictures) {
      if (!image) continue;
      const id = await addPicture(file, pictureCanvas(image));
      page.image(id, box[0] * scale + startX, box[1] * scale + startY, (box[2] - box[0]) * scale, (box[3] - box[1]) * scale);
    }
    page.place(scale, startX, startY);
    for (const fill of sceneFills(scene, visible)) {
      page.fillStyle(fill.color, fill.alpha);
      page.triangle(fill.points);
    }
    for (const line of scenePolylines(scene, visible)) {
      const lineWidth = Math.max(THINNEST, line.weight * 0.01) * MM;
      page.strokeStyle(line.color, line.alpha, lineWidth, pageDash(scene, line, scale, lineWidth));
      page.line(simplifyLine(line.points, (OFF * MM) / scale));
    }
    for (const point of scenePoints(scene, visible)) {
      page.strokeStyle(point.color, point.alpha, DOT * MM, null);
      page.line([point.x, point.y]);
    }
    for (const label of scene.labels) {
      if (!visible(label.l)) continue;
      const [a, b, c, d, e, f] = labelMatrix(label);
      const rgb = labelRgb(label, [0, 0, 0], [255, 255, 255]);
      page.fillStyle(`#${rgb.map((v) => v.toString(16).padStart(2, '0')).join('')}`, Math.round((label.op ?? 1) * 255));
      // The matrix is for a font size of 100 with y down; here it is 1 with y up.
      const em = 100 * scale;
      page.label(label, [a * em, b * em, -c * em, -d * em, e * scale + startX, f * scale + startY], fonts);
    }
  }

  const pages = file.reserve();
  const sheet = await page.finish(file, pages, fonts);
  file.set(pages, `<< /Type /Pages /Kids [${sheet} 0 R] /Count 1 >>`);
  const root = file.add(`<< /Type /Catalog /Pages ${pages} 0 R >>`);
  return file.finish(root, { title: scene.layout, created: new Date() });
}

/** The dashes of a line in page units; null when it is solid, or looks so. */
function pageDash(scene: CadScene, line: Polyline, scale: number, lineWidth: number) {
  const dash = dashArray(scene, line);
  if (!dash) return null;
  const array = dash.array.map((v) => v * scale);
  // The round ends of the dashes reach into a gap by the width of the line.
  if (!array.some((v, i) => i % 2 && v > lineWidth + FINE_GAP * MM)) return null;
  const period = array.reduce((sum, v) => sum + v, 0);
  // Not below zero, which some readers do not take.
  return { array, offset: (((dash.offset * scale) % period) + period) % period };
}

function lazy(make: () => GlyphReader): GlyphReader {
  let made: GlyphReader | undefined;
  return (text, label) => (made ??= make())(text, label);
}
