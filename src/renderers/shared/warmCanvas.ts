/** What Office files use most. The browser looks for a font on the computer when it first draws with it. */
const FONTS = ['Calibri', 'Arial', 'Times New Roman', 'Cambria', 'Aptos', 'Aptos Narrow', 'Segoe UI', 'sans-serif'];
const STYLES = ['', 'bold ', 'italic '];

let warm: Promise<void> | null = null;

/**
 * Let the browser find the usual fonts and start up its canvas before the
 * first file comes: together that takes longer than reading most files. In
 * small steps, so that the page stays responsive.
 */
export function warmCanvas(): Promise<void> {
  return (warm ??= paint());
}

async function paint(): Promise<void> {
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = 256;
  const context = canvas.getContext('2d');
  if (!context) return;
  context.fillRect(0, 0, 8, 8);
  context.drawImage(canvas, 0, 0, 8, 8, 8, 8, 8, 8);
  for (const font of FONTS) {
    for (const style of STYLES) {
      context.font = `${style}14px ${font.includes(' ') ? `"${font}"` : font}`;
      context.fillText('The quick brown fox 0123456789', 0, 20);
    }
    context.putImageData(context.getImageData(0, 0, 1, 1), 0, 0); // draws what was only noted so far
    await new Promise((resolve) => setTimeout(resolve));
  }
  canvas.width = canvas.height = 0;
}
