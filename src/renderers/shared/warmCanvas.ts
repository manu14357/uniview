/** What Office files use most. The browser looks for a font on the computer when it first draws with it. */
const FONTS = ['Calibri', 'Arial', 'Times New Roman', 'Cambria', 'Aptos', 'Aptos Narrow', 'Segoe UI', 'sans-serif'];
const STYLES = ['', 'bold ', 'italic '];
const SIDE = 512;

let warm: Promise<void> | null = null;

/**
 * Let the browser find the usual fonts and start up its canvas before the
 * first file comes: together that takes longer than reading most files. In
 * small steps, so that the page stays responsive.
 */
export function warmCanvas(): Promise<void> {
  return (warm ??= paint().catch(() => undefined)); // a file is drawn without it as well
}

async function paint(): Promise<void> {
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = SIDE;
  const context = canvas.getContext('2d');
  if (!context) return;
  shapes(context);
  await flush(canvas);
  for (const [line, font] of FONTS.entries()) {
    for (const [i, style] of STYLES.entries()) {
      context.font = `${style}${14 + 4 * i}px ${font.includes(' ') ? `"${font}"` : font}`;
      context.fillText('The quick brown fox jumps over 0123456789', 4, 20 + 60 * line + 20 * i);
    }
    await flush(canvas);
  }
  canvas.width = canvas.height = 0;
}

/** One of each kind that pages are made of; a graphics card prepares for each when it is first drawn. */
function shapes(context: CanvasRenderingContext2D) {
  context.fillStyle = '#fff';
  context.fillRect(0, 0, SIDE, SIDE);
  const gradient = context.createLinearGradient(0, 0, SIDE, 0);
  gradient.addColorStop(0, '#48c');
  gradient.addColorStop(1, '#fff');
  context.save();
  context.beginPath();
  context.ellipse(200, 200, 150, 90, 0, 0, 7);
  context.clip();
  context.fillStyle = gradient;
  context.fillRect(0, 0, SIDE, SIDE);
  context.restore();
  context.beginPath();
  context.moveTo(20, 20);
  context.bezierCurveTo(200, 10, 90, 300, 400, 400);
  context.lineTo(300, 60);
  context.fill();
  context.stroke();
  context.setLineDash([4, 2]);
  context.strokeRect(10.5, 10.5, 200, 100);
  context.drawImage(context.canvas, 0, 0, 100, 100, 300, 300, 160, 160);
}

/**
 * Have it drawn now, not only noted. Reading pixels would do that too, but then
 * browsers go on without the graphics card, which the pages are drawn with.
 */
async function flush(canvas: HTMLCanvasElement) {
  (await createImageBitmap(canvas)).close();
}
