import { ACCEPTED_EXTENSIONS } from '../../src/core/formats';
import { LOGOS, type Logo } from '../../demo/samples';

export type Group = 'model' | 'drawing' | 'document' | 'sheet' | 'image' | 'text' | 'video' | 'sound' | 'other';

/** What the filter offers, in order. */
export const GROUPS: [group: Group, label: string][] = [
  ['model', '3D models'],
  ['drawing', 'Drawings'],
  ['document', 'Documents'],
  ['sheet', 'Tables'],
  ['image', 'Images'],
  ['text', 'Text'],
];
/** Those that the page plays itself: the viewer knows nothing of them. */
export const MEDIA_GROUPS: [group: Group, label: string][] = [
  ['video', 'Videos'],
  ['sound', 'Sound'],
];

interface Kind {
  group: Group;
  label: string;
  logo?: Logo;
}

const kinds = (group: Group, list: Record<string, [label: string, logo?: Logo]>) =>
  Object.entries(list).flatMap(([extensions, [label, logo]]) => extensions.split(' ').map((extension) => [extension, { group, label, logo }] as const));

const KINDS = new Map<string, Kind>([
  ...kinds('model', {
    sldprt: ['SolidWorks part', 'dassaultsystemes'],
    sldasm: ['SolidWorks assembly', 'dassaultsystemes'],
    'eprt easm': ['eDrawings model', 'dassaultsystemes'],
    catpart: ['CATIA part', 'dassaultsystemes'],
    catproduct: ['CATIA assembly', 'dassaultsystemes'],
    cgr: ['CATIA picture model', 'dassaultsystemes'],
    ipt: ['Inventor part', 'autodesk'],
    iam: ['Inventor assembly', 'autodesk'],
    'f3d f3z': ['Fusion 360 design', 'autodesk'],
    prt: ['NX or Creo part', 'siemens'],
    asm: ['Creo or Solid Edge assembly'],
    par: ['Solid Edge part', 'siemens'],
    psm: ['Solid Edge sheet metal', 'siemens'],
    jt: ['JT model', 'siemens'],
    'x_t x_b xmt_txt xmt_bin': ['Parasolid model', 'siemens'],
    'step stp stpz p21': ['STEP model'],
    'iges igs': ['IGES model'],
    'sat sab asat asab smt smb smbh': ['ACIS model'],
    '3dm': ['Rhino model'],
    fcstd: ['FreeCAD model'],
    'onshape-bundle': ['Onshape bundle'],
    'glb gltf': ['glTF model', 'gltf'],
    stl: ['STL model'],
    obj: ['OBJ model'],
    '3mf': ['3MF model'],
    'usd usda usdc usdz': ['OpenUSD model'],
  }),
  ...kinds('drawing', {
    dwg: ['AutoCAD drawing', 'autocad'],
    dxf: ['DXF drawing', 'autocad'],
    dwt: ['AutoCAD template', 'autocad'],
    dws: ['AutoCAD standards', 'autocad'],
    slddrw: ['SolidWorks drawing', 'dassaultsystemes'],
    idw: ['Inventor drawing', 'autodesk'],
  }),
  ...kinds('document', {
    pdf: ['PDF document'],
    'doc docx docm dot dotx dotm': ['Word document'],
    rtf: ['Rich text'],
    'ppt pptx pptm pps ppsx ppsm potx potm': ['Presentation'],
    'eml emlx mbox msg oft mht mhtml tnef dat': ['Mail'],
  }),
  ...kinds('sheet', {
    'xls xlsx xlsm xlsb': ['Excel workbook'],
    ods: ['Spreadsheet'],
    'csv tsv': ['Table'],
  }),
  ...kinds('image', {
    'png apng jpg jpeg jpe jfif gif webp avif bmp dib ico cur svg': ['Picture'],
    'tif tiff': ['TIFF scan'],
  }),
  ...kinds('text', {
    'htm html xhtml': ['Web page'],
    'md markdown': ['Markdown', 'markdown'],
    json: ['JSON', 'json'],
    'txt text log xml yml yaml ini cfg conf config': ['Text'],
    'nc gcode cnc tap mpf ngc': ['CNC program'],
    gbr: ['Gerber data'],
    'rs js mjs cjs jsx ts mts cts tsx py pyw c h cc cpp cxx hh hpp hxx ino cs java kt kts scala swift dart go zig rb php pl pm lua r m jl sh bash zsh fish ps1 psm1 bat cmd sql css scss sass less vue svelte vb vbs bas pas f90 hs ml fs ex exs erl clj lsp lisp dcl scad glsl hlsl wgsl':
      ['Source code'],
    'toml properties env reg inf plist csproj vcxproj sln gradle cmake mk lock editorconfig gitignore gitattributes gitmodules dockerignore npmrc jsonc json5 jsonl ndjson proto graphql xaml xsd xsl rst adoc tex bib srt vtt diff patch': ['Text'],
  }),
  ...kinds('video', { 'mp4 m4v webm mov mkv ogv': ['Video'] }),
  ...kinds('sound', { 'mp3 wav flac m4a aac ogg oga opus': ['Sound'] }),
  ...kinds('other', { 'zip 7z tar tgz rar': ['Archive'], 'lnk url appref-ms': ['Shortcut'] }),
]);

const ACCEPTED = new Set(ACCEPTED_EXTENSIONS);

/** The last ending, in small letters. Creo saves versions as `bolt.prt.3`. */
export function extensionOf(name: string): string {
  const [, extension = ''] = /\.([^.\\/]+)$/.exec(name.replace(/(\.(?:prt|asm))\.\d+$/i, '$1')) ?? [];
  return extension.toLowerCase();
}

/** Those that open like folders. */
export const isArchive = (name: string) => /.\.(zip|7z|tar|tar\.gz|tgz)$/i.test(name);
/** Those that files can be packed into. */
export const isPackName = (name: string) => /.\.(zip|tar\.gz|tgz)$/i.test(name);

export const canShow = (name: string) => ACCEPTED.has(`.${extensionOf(name)}`);

export function kindOf(name: string): Kind {
  const extension = extensionOf(name);
  return KINDS.get(extension) ?? { group: 'other', label: extension ? `${extension.toUpperCase()} file` : 'File' };
}

const logos = import.meta.glob<string>('../../demo/public/logos/*.svg', { eager: true, query: '?url', import: 'default' });
export const logoOf = (logo: Logo) => ({ ...LOGOS[logo], url: logos[`../../demo/public/logos/${logo}.svg`] });

export const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });

export function formatSize(bytes: number): string {
  if (bytes < 1000) return `${bytes} B`;
  const power = Math.min(Math.floor(Math.log10(bytes) / 3), 4);
  const value = bytes / 1000 ** power;
  return `${value < 10 ? value.toFixed(1) : Math.round(value)} ${['', 'KB', 'MB', 'GB', 'TB'][power]}`;
}

const today = new Intl.DateTimeFormat(undefined, { timeStyle: 'short' });
const day = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' });
export function formatDate(time: number): string {
  if (!time) return '';
  const date = new Date(time);
  return date.toDateString() === new Date().toDateString() ? `Today, ${today.format(date)}` : day.format(date);
}
