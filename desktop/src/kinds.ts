import { ACCEPTED_EXTENSIONS } from '../../src/core/formats';
import { LOGOS, type Logo } from '../../demo/samples';

export type Group = 'model' | 'drawing' | 'document' | 'sheet' | 'image' | 'text' | 'other';

/** What the filter offers, in order. */
export const GROUPS: [group: Group, label: string][] = [
  ['model', '3D models'],
  ['drawing', 'Drawings'],
  ['document', 'Documents'],
  ['sheet', 'Tables'],
  ['image', 'Images'],
  ['text', 'Text'],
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
  }),
]);

const ACCEPTED = new Set(ACCEPTED_EXTENSIONS);

/** The last ending, in small letters. Creo saves versions as `bolt.prt.3`. */
export function extensionOf(name: string): string {
  const [, extension = ''] = /\.([^.\\/]+)$/.exec(name.replace(/(\.(?:prt|asm))\.\d+$/i, '$1')) ?? [];
  return extension.toLowerCase();
}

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
