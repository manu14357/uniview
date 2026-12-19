/**
 * Copy a text that is still on its way. The browser must be asked right when
 * the key is pressed, so it gets a promise where it takes one.
 */
export async function copyText(text: Promise<string>): Promise<void> {
  try {
    if (typeof ClipboardItem !== 'undefined' && navigator.clipboard?.write) {
      const blob = text.then((t) => new Blob([t], { type: 'text/plain' }));
      await navigator.clipboard.write([new ClipboardItem({ 'text/plain': blob })]);
    } else {
      await navigator.clipboard.writeText(await text);
    }
  } catch {
    // The page may not use the clipboard, for example in a frame: take the old way.
    const area = document.createElement('textarea');
    area.value = await text.catch(() => '');
    area.style.cssText = 'position:fixed;opacity:0';
    const focused = document.activeElement as HTMLElement | null;
    document.body.append(area);
    area.select();
    document.execCommand('copy');
    area.remove();
    focused?.focus({ preventScroll: true });
  }
}
