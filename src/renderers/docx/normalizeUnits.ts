// WordprocessingML lets a measure carry its own unit (w:sz="6mm",
// w:left="1in"); docx-preview only understands bare numbers, pt, px and %.
// Teams transcripts are written this way and render with 3 pt text.

const MEASURE = /(\s[\w:]+=")(-?\d+(?:\.\d+)?)(mm|cm|in|pc|pi)"/g;
const POINTS: Record<string, number> = { mm: 72 / 25.4, cm: 72 / 2.54, in: 72, pc: 12, pi: 12 };

/** Rewrite unit-suffixed measures in one XML part as points. */
export function measuresToPoints(xml: string): string {
  return xml.replace(MEASURE, (_, attr: string, value: string, unit: string) => {
    const points = Math.round(Number(value) * POINTS[unit] * 100) / 100;
    return `${attr}${points}pt"`;
  });
}

const PART = /^word\/[^/]+\.xml$/;

/** The package with every unit-suffixed measure in points, or itself if it has none. */
export async function normalizeDocxUnits(data: ArrayBuffer): Promise<ArrayBuffer> {
  const { default: JSZip } = await import('jszip');
  const zip = await JSZip.loadAsync(data);
  let changed = false;
  for (const name of Object.keys(zip.files)) {
    if (!PART.test(name)) continue;
    const xml = await zip.file(name)!.async('string');
    const fixed = measuresToPoints(xml);
    if (fixed !== xml) {
      zip.file(name, fixed);
      changed = true;
    }
  }
  return changed ? zip.generateAsync({ type: 'arraybuffer', compression: 'STORE' }) : data;
}
