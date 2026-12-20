/**
 * Paints the display lists of the Office engines (`office/drawing`, Rust) on a
 * canvas:
 *
 *     const pictures = new PictureStore((id) => engine.call('picture', [document, id]));
 *     await pictures.load(picturesOf(list), scale);
 *     context.setTransform(scale, 0, 0, scale, -left, -top);
 *     paintList(context, list, pictures);
 *
 * `textOf` and `linksOf` read what a text layer needs from the same list.
 */
export { picturesOf, type DisplayList, type PictureNeed } from './format';
export { paintList, type Ink } from './paintList';
export type { PictureEffect } from './pictureEffects';
export { PictureStore, type Picture, type PictureFile, type PictureSource } from './pictures';
export { linksOf, textOf } from './readList';
