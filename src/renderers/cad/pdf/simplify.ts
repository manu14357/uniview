/**
 * Leave out the points of a line (x, y, x, y…) that are hardly off it, by the
 * method of Douglas and Peucker. No point left out is further than `tolerance`
 * from the line that is left. The ends stay.
 */
export function simplifyLine(points: readonly number[], tolerance: number): readonly number[] {
  const count = points.length >> 1;
  if (count < 3) return points;
  const keep = new Uint8Array(count);
  keep[0] = keep[count - 1] = 1;
  // Spans still to look at; not by recursion, which a long spiral could exhaust.
  const spans = [0, count - 1];
  while (spans.length) {
    const to = spans.pop()!;
    const from = spans.pop()!;
    const ax = points[from * 2];
    const ay = points[from * 2 + 1];
    const dx = points[to * 2] - ax;
    const dy = points[to * 2 + 1] - ay;
    const length = dx * dx + dy * dy;
    let worst = tolerance * tolerance;
    let split = 0;
    for (let i = from + 1; i < to; i++) {
      const x = points[i * 2] - ax;
      const y = points[i * 2 + 1] - ay;
      // Distance to the piece of line between the ends, not beyond them: a line may turn back.
      const along = length ? Math.max(0, Math.min(1, (x * dx + y * dy) / length)) : 0;
      const offX = x - along * dx;
      const offY = y - along * dy;
      const off = offX * offX + offY * offY;
      if (off > worst) {
        worst = off;
        split = i;
      }
    }
    if (!split) continue;
    keep[split] = 1;
    spans.push(from, split, split, to);
  }
  return points.filter((_, i) => keep[i >> 1]);
}
