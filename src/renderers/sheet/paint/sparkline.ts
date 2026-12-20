import type { Sparkline } from '../protocol';
import type { Box } from './fills';

type ColorOf = (color: string | null) => string;

/** A small chart in a cell. Its edges lie on whole pixels, so that it is sharp at every zoom. */
export function paintSparkline(context: CanvasRenderingContext2D, spark: Sparkline, [x, y, width, height]: Box, scale: number, colorOf: ColorOf): void {
  const count = spark.points.length;
  const weight = Math.max(1, (spark.weight ?? 0) * (4 / 3) * scale);
  const dot = Math.max(1.5 * scale, weight * 1.25);
  // Half of a line or dot stands out on each side.
  const gap = Math.round(2 * scale + (spark.line ? (spark.marks ? dot : weight / 2) : 0));
  const [left, top] = [x + gap, y + gap];
  const [w, h] = [width - 1 - 2 * gap, height - 1 - 2 * gap];
  if (!count || w < 1 || h < 1) return;
  const down = (part: number) => top + (1 - part) * h;
  const marks = new Map(spark.marks);

  if (spark.line) {
    const across = (i: number) => left + (count > 1 ? (i / (count - 1)) * w : w / 2);
    const disc = (i: number, radius: number, color: string | null) => {
      context.fillStyle = colorOf(color);
      context.beginPath();
      context.arc(across(i), down(spark.points[i]!), radius, 0, Math.PI * 2);
      context.fill();
    };
    axis();
    context.strokeStyle = colorOf(spark.color);
    context.lineWidth = weight;
    context.lineJoin = 'round';
    context.lineCap = 'round';
    context.setLineDash([]);
    context.beginPath();
    spark.points.forEach((point, i) => {
      if (point === null) return;
      if (i && spark.points[i - 1] !== null) context.lineTo(across(i), down(point));
      else context.moveTo(across(i), down(point));
    });
    context.stroke();
    context.lineCap = 'butt';
    context.lineJoin = 'miter';
    spark.points.forEach((point, i) => {
      // A number between two gaps has no line.
      if (point !== null && (spark.points[i - 1] ?? spark.points[i + 1] ?? null) === null) disc(i, weight, spark.color);
    });
    for (const [i, color] of marks) disc(i, dot, color);
    return;
  }

  const zero = Math.round(down(spark.zero));
  const edge = (i: number) => Math.round(left + (i * w) / count);
  const space = w / count >= 3 ? Math.max(1, Math.round((w / count) * 0.2)) : 0;
  spark.points.forEach((point, i) => {
    if (point === null) return;
    const end = Math.round(down(point));
    // The smallest one is seen as well; it stands below the axis only if it is negative.
    const isBelow = point < spark.zero || spark.zero === 1;
    const size = Math.max(1, Math.abs(end - zero));
    context.fillStyle = colorOf(marks.get(i) ?? (marks.has(i) ? null : spark.color));
    context.fillRect(edge(i), isBelow ? zero : zero - size, Math.max(1, edge(i + 1) - edge(i) - space), size);
  });
  axis();

  function axis() {
    if (spark.axis === undefined) return;
    const thick = Math.max(1, Math.round(0.75 * scale));
    context.fillStyle = colorOf(spark.axis);
    context.fillRect(Math.round(left), Math.round(down(spark.zero) - thick / 2), Math.round(w), thick);
  }
}
