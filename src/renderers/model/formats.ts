import type { SupportedFormat } from '../../core/types';
import type { ModelFormat } from './shared/format';
import { acis } from './acis';
import { catia } from './catia';
import { creo } from './creo';
import { edrawings } from './edrawings';
import { freecad } from './freecad';
import { fusion } from './fusion';
import { gltf } from './gltf';
import { iges } from './iges';
import { inventor } from './inventor';
import { jt } from './jt';
import { mesh } from './mesh';
import { nx } from './nx';
import { onshape } from './onshape';
import { parasolid } from './parasolid';
import { rhino } from './rhino';
import { solidedge } from './solidedge';
import { solidworks } from './solidworks';
import { step } from './step';
import { usd } from './usd';

/** Every 3D format; see the folder of the same name. */
export const MODEL_FORMATS: readonly ModelFormat[] = [
  step,
  gltf,
  mesh,
  jt,
  iges,
  solidworks,
  inventor,
  nx,
  creo,
  catia,
  fusion,
  freecad,
  rhino,
  solidedge,
  edrawings,
  onshape,
  usd,
  parasolid,
  acis,
];

/** The reader for a file. Some formats share an extension: then the bytes decide. */
export function engineFor(format: SupportedFormat, data: ArrayBuffer): ModelFormat {
  const candidates = MODEL_FORMATS.filter((m) => format in m.extensions);
  const head = new Uint8Array(data, 0, Math.min(data.byteLength, 4096));
  const ascii = String.fromCharCode(...head.subarray(0, 256));
  const match = candidates.find((m) => m.detect?.(head, ascii) === format);
  // Rather a reader that cannot tell than one that says the file is not its own.
  return match ?? candidates.find((m) => !m.detect) ?? candidates[0];
}
