import type { Entry } from '../entry';
import { canShow, extensionOf, isArchive, kindOf } from '../kinds';

/** What a file is looked at with. `facts` is for those that nothing here can show. */
export type LookKind = 'viewer' | 'video' | 'sound' | 'text' | 'archive' | 'folder' | 'facts';

/** Text whose name says it without an ending, or with one that says something else. */
const TEXT_NAMES = /^(makefile|gnumakefile|dockerfile|containerfile|jenkinsfile|vagrantfile|procfile|gemfile|rakefile|brewfile|justfile|licen[cs]e|copying|readme|changelog|authors|contributors|notice|todo|install)$|^(makefile|dockerfile|containerfile|\.env)\.[^.]+$/i;

/** What the page reads as text itself: source code, programs of machines and the like. */
export const isPlainText = (name: string) => !canShow(name) && (kindOf(name).group === 'text' || TEXT_NAMES.test(name) || /^\.[a-z]+(rc|ignore|profile)$/i.test(name));

/** What shows a file or folder. What the viewer knows goes to it. */
export function lookOf({ name, isFolder }: Pick<Entry, 'name' | 'isFolder'>): LookKind {
  if (isFolder) return 'folder';
  if (canShow(name)) return 'viewer';
  const { group } = kindOf(name);
  if (group === 'video' || group === 'sound') return group;
  if (isPlainText(name)) return 'text';
  return isArchive(name) ? 'archive' : 'facts';
}

/** Those that every browser shows itself, so that two of them can lie over each other. */
export const isPicture = (name: string) => /^(png|apng|jpe?g|jpe|jfif|gif|webp|avif|bmp|svg)$/.test(extensionOf(name));

/** Whether two files can be compared line by line: also those that the viewer shows as text. */
export const hasLines = (name: string) => isPlainText(name) || /^(txt|text|log|xml|ya?ml|ini|cfg|conf|config|json|md|markdown|csv|tsv|html?|xhtml|step|stp|p21|iges|igs|dxf)$/.test(extensionOf(name));

/** `1:05`, and from an hour on `1:02:03`. */
export function clockOf(seconds: number): string {
  const whole = Number.isFinite(seconds) ? Math.max(Math.floor(seconds), 0) : 0;
  const two = (value: number) => String(value).padStart(2, '0');
  const [hours, minutes] = [Math.floor(whole / 3600), Math.floor(whole / 60) % 60];
  return hours ? `${hours}:${two(minutes)}:${two(whole % 60)}` : `${minutes}:${two(whole % 60)}`;
}
