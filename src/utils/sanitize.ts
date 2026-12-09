const SAFE_LINK = /^(https?:|mailto:|tel:|#)/i;
const SAFE_SRC = /^(data:image\/|blob:|https?:)/i;
const DROP_TAGS = 'script, iframe, object, embed, frame, frameset, base, meta, link[rel="import"], form';

/**
 * Remove anything executable from DOM a third-party renderer produced:
 * script-like elements, inline event handlers and javascript: URLs.
 * Links open in a new tab without access to the viewer.
 */
export function sanitizeTree(root: ParentNode): void {
  root.querySelectorAll(DROP_TAGS).forEach((el) => el.remove());
  const walker = document.createTreeWalker(root as Node, NodeFilter.SHOW_ELEMENT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const el = node as Element;
    for (const attr of Array.from(el.attributes)) {
      const name = attr.name.toLowerCase();
      if (name.startsWith('on') || name === 'formaction' || name === 'srcdoc') {
        el.removeAttribute(attr.name);
      } else if ((name === 'href' || name === 'xlink:href') && !SAFE_LINK.test(attr.value.trim())) {
        el.removeAttribute(attr.name);
      } else if (name === 'src' && !SAFE_SRC.test(attr.value.trim())) {
        el.removeAttribute(attr.name);
      }
    }
    if (el.tagName === 'A' && el.getAttribute('href') && !el.getAttribute('href')!.startsWith('#')) {
      el.setAttribute('target', '_blank');
      el.setAttribute('rel', 'noopener noreferrer');
    }
  }
}

/** Escape text for use inside HTML. */
export function escapeHtml(text: string): string {
  return text.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
}
