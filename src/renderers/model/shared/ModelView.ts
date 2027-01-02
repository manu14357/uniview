import { createProgram, parseColor, uniforms, type Uniforms } from '../../../utils/webgl';
import {
  cameraBasis,
  dot,
  fitModelScale,
  nearestAngle,
  STANDARD_VIEWS,
  targetAround,
  type Camera,
  type StandardView,
  type Vec3,
} from './camera';
import { multiDraw, type DrawList, type MultiDraw } from './drawList';
import { Geometry, MESH_ATTRIBUTE, type Place, type Pool } from './geometry';
import { glassMeshes, isGlass } from './glass';
import { LINK_SIZE, MATRIX_SIZE, meshesByBlock, type MeshRange, type ModelScene } from './protocol';
import { Pace, SIMPLEST } from './pace';
import { boxOf } from './partScene';
import { SimpleVersions, type Version } from './simpleVersions';
import { DRAW_COST, SlowPicture, STEP_COST, type Drawing } from './slowPicture';

export interface ModelPalette {
  background: string;
  /** Parts whose file states no colour. */
  part: string;
  edge: string;
  /** The selected part. */
  accent: string;
}

/** Texels of the instance texture per placed mesh: three matrix rows and a colour. */
const INSTANCE_TEXELS = 4;
const TEXTURE_WIDTH = 2048;

const HIDDEN = 0;
const SHOWN = 1;
const SELECTED = 2;

/** What is drawn of the faces. */
const SOLID = 0;
const GLASS = 1;
/** The selected parts where others hide them, and then again where they are seen. */
const THROUGH = 2;
const IN_FRONT = 3;

/**
 * Which placed mesh is drawn: one of those with the same mesh, which follow each
 * other. The first one is known, or the vertex says of which mesh it is. Numbers
 * above those of all placed meshes are places in a list, of the ones in the view.
 */
const OF_MESH = `
layout(location=${MESH_ATTRIBUTE}) in uint aMesh;
uniform highp usampler2D uFirsts;
uniform highp usampler2D uSeen;
uniform int uFirst;
uniform int uMeshes;
uniform int uPlaced;
int placed() {
  int at = uFirst;
  if (at < 0) {
    int mesh = uMeshes + int(aMesh);
    at = int(texelFetch(uFirsts, ivec2(mesh % ${TEXTURE_WIDTH}, mesh / ${TEXTURE_WIDTH}), 0).r);
  }
  at += gl_InstanceID;
  if (at < uPlaced) return at;
  at -= uPlaced;
  return int(texelFetch(uSeen, ivec2(at % ${TEXTURE_WIDTH}, at / ${TEXTURE_WIDTH}), 0).r);
}`;

/** A certain one. */
const OF_CALL = `
uniform int uFirst;
int placed() { return uFirst; }`;

const place = (placed: string) => `#version 300 es
precision highp float;
precision highp int;
layout(location=0) in vec3 aPosition;
${placed}
uniform sampler2D uInstances;
uniform highp usampler2D uStates;
uniform mat3 uAxes;
uniform vec3 uTarget;
uniform vec3 uScale;
int instance;
uint state;
mat3 turn;
vec4 own;
vec4 place() {
  instance = placed();
  state = texelFetch(uStates, ivec2(instance % ${TEXTURE_WIDTH}, instance / ${TEXTURE_WIDTH}), 0).r;
  ivec2 at = ivec2((instance * ${INSTANCE_TEXELS}) % ${TEXTURE_WIDTH}, (instance * ${INSTANCE_TEXELS}) / ${TEXTURE_WIDTH});
  vec4 x = texelFetch(uInstances, at, 0);
  vec4 y = texelFetch(uInstances, at + ivec2(1, 0), 0);
  vec4 z = texelFetch(uInstances, at + ivec2(2, 0), 0);
  own = texelFetch(uInstances, at + ivec2(3, 0), 0);
  turn = transpose(mat3(x.xyz, y.xyz, z.xyz));
  if (state == ${HIDDEN}u) return vec4(2.0, 2.0, 2.0, 1.0);
  vec3 point = turn * aPosition + vec3(x.w, y.w, z.w);
  vec3 screen = (point - uTarget) * uAxes;
  // Depth is measured from the model's centre, so that it spans the model.
  float depth = dot(point, uAxes[2]);
  return vec4(screen.xy * uScale.xy, -depth * uScale.z, 1.0);
}`;

const FACE_VS = `${place(OF_MESH)}
layout(location=1) in vec4 aNormal;
layout(location=2) in vec4 aColor;
uniform vec3 uPart;
uniform vec3 uAccent;
uniform float uPixel;
uniform highp int uPass;
out vec3 vNormal;
out vec4 vColor;
void main() {
  gl_Position = place();
  if (uPass >= ${THROUGH} && state != ${SELECTED}u) gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
  // Cofactors turn normals correctly under mirroring and uneven scaling.
  mat3 normals = mat3(cross(turn[1], turn[2]), cross(turn[2], turn[0]), cross(turn[0], turn[1]));
  vNormal = (normals * aNormal.xyz) * uAxes;
  // A face steps back by what it falls away within a pixel, so that its edges
  // lie in front of it. The GPU's own offset for this errs on thin triangles.
  float slope = min(length(vNormal.xy) / max(abs(vNormal.z), 1e-6), 12.0);
  gl_Position.z += (1.5 * slope * uPixel) * uScale.z;
  vec4 color = own.a > 0.0 ? own : aColor;
  vColor = color.a > 0.0 ? color : vec4(uPart, 1.0);
  if (state == ${SELECTED}u) vColor = vec4(mix(vColor.rgb, uAccent, 0.7), max(vColor.a, 0.6));
}`;

/**
 * Of a model without glass, the GPU can skip what lies behind the faces drawn
 * so far: only if no pixel can be discarded, it knows them before their colour.
 */
const faceFs = (hasGlass: boolean) => `#version 300 es
precision highp float;
in vec3 vNormal;
in vec4 vColor;
uniform highp int uPass;
uniform vec3 uAccent;
out vec4 outColor;
void main() {
  if (uPass == ${THROUGH}) {
    outColor = vec4(uAccent, 0.3);
    return;
  }
  bool solid = vColor.a > 0.99;
  ${hasGlass ? `if (solid != (uPass != ${GLASS})) discard;` : ''}
  vec3 n = normalize(vNormal);
  if (n.z < 0.0) n = -n;
  float key = max(dot(n, normalize(vec3(-0.35, 0.55, 0.76))), 0.0);
  float fill = max(dot(n, normalize(vec3(0.7, -0.2, 0.68))), 0.0);
  float shine = pow(max(dot(n, normalize(vec3(-0.18, 0.28, 0.94))), 0.0), 48.0);
  // Something pure black would have no shape: no light changes it, and its lines are as dark.
  vec3 seen = vColor.rgb + max(0.0, 0.2 - max(vColor.r, max(vColor.g, vColor.b)));
  vec3 lit = seen * (0.34 + 0.56 * key + 0.2 * fill) + vec3(0.1 * shine);
  outColor = vec4(lit, solid ? 1.0 : vColor.a);
}`;

const EDGE_VS = `${place(OF_MESH)}
uniform vec3 uAccent;
uniform vec3 uEdge;
out vec3 vColor;
void main() {
  gl_Position = place();
  gl_Position.z -= 0.00012; // in front of the faces it borders
  vColor = state == ${SELECTED}u ? uAccent * 0.6 : uEdge;
}`;

const EDGE_FS = `#version 300 es
precision mediump float;
in vec3 vColor;
out vec4 outColor;
void main() { outColor = vec4(vColor, 1.0); }`;

const PICK_VS = `${place(OF_CALL)}
flat out uint vInstance;
void main() {
  gl_Position = place();
  vInstance = uint(instance) + 1u;
}`;

const PICK_FS = `#version 300 es
precision highp float;
precision highp int;
flat in uint vInstance;
layout(location=0) out vec4 outInstance;
layout(location=1) out vec4 outDepth;
vec4 bytes(uint v) { return vec4(v & 255u, (v >> 8) & 255u, (v >> 16) & 255u, v >> 24) / 255.0; }
void main() {
  outInstance = bytes(vInstance);
  outDepth = bytes(uint(gl_FragCoord.z * 16777214.0));
}`;

/** Puts a finished picture on the screen. */
const COPY_VS = `#version 300 es
void main() { gl_Position = vec4(vec2(gl_VertexID & 1, gl_VertexID >> 1) * 4.0 - 1.0, 0.0, 1.0); }`;

const COPY_FS = `#version 300 es
precision highp float;
uniform sampler2D uPicture;
uniform highp ivec2 uCorner;
out vec4 outColor;
void main() { outColor = texelFetch(uPicture, ivec2(gl_FragCoord.xy) - uCorner, 0); }`;

const PLACE_UNIFORMS = ['uInstances', 'uStates', 'uAxes', 'uTarget', 'uScale'];
const MESH_UNIFORMS = [...PLACE_UNIFORMS, 'uFirst', 'uFirsts', 'uMeshes', 'uSeen', 'uPlaced'];
const FACE_UNIFORMS = [...MESH_UNIFORMS, 'uPart', 'uAccent', 'uPixel', 'uPass'];

interface Programs {
  face: WebGLProgram;
  faceU: Uniforms;
  /** For the faces of large models without glass, once there was time to make it. */
  opaque: { program: WebGLProgram; u: Uniforms } | null;
  edge: WebGLProgram;
  edgeU: Uniforms;
  pick: WebGLProgram;
  pickU: Uniforms;
  copy: WebGLProgram;
  copyU: Uniforms;
  multi: MultiDraw | null;
}

interface Surface {
  canvas: HTMLCanvasElement;
  gl: WebGL2RenderingContext;
  programs: Programs;
}

function createPrograms(gl: WebGL2RenderingContext): Programs {
  const face = createProgram(gl, FACE_VS, faceFs(true));
  const edge = createProgram(gl, EDGE_VS, EDGE_FS);
  const pick = createProgram(gl, PICK_VS, PICK_FS);
  const copy = createProgram(gl, COPY_VS, COPY_FS);
  gl.vertexAttribI4ui(MESH_ATTRIBUTE, 0, 0, 0, 0); // of vertices without
  gl.enable(gl.DEPTH_TEST);
  gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
  return {
    face,
    faceU: uniforms(gl, face, FACE_UNIFORMS),
    opaque: null,
    edge,
    edgeU: uniforms(gl, edge, [...MESH_UNIFORMS, 'uEdge', 'uAccent']),
    pick,
    pickU: uniforms(gl, pick, [...PLACE_UNIFORMS, 'uFirst']),
    copy,
    copyU: uniforms(gl, copy, ['uPicture', 'uCorner']),
    multi: multiDraw(gl),
  };
}

function createSurface(): Surface {
  const canvas = document.createElement('canvas');
  canvas.className = 'uv-model-canvas';
  canvas.setAttribute('aria-hidden', 'true');
  canvas.width = canvas.height = 1; // sized by the view that uses it
  const gl = canvas.getContext('webgl2', {
    antialias: true,
    alpha: false,
    depth: true,
    stencil: false,
    preserveDrawingBuffer: true, // other views draw beside this one, see `room`
    powerPreference: 'high-performance',
  });
  if (!gl) throw new Error('WebGL2 is not available in this browser.');
  return { canvas, gl, programs: createPrograms(gl) };
}

/** The surface of the last closed view, for the next one: making one is slow. */
let spare: Surface | null = null;

function takeSurface(): Surface {
  const surface = spare;
  spare = null;
  return surface && !surface.gl.isContextLost() ? surface : createSurface();
}

function returnSurface(surface: Surface) {
  if (spare || surface.gl.isContextLost()) {
    surface.gl.getExtension('WEBGL_lose_context')?.loseContext();
    return;
  }
  spare = surface; // with its size: making a drawing buffer takes the GPU a while
}

const MIN_ZOOM = 1 / 20;
const MAX_ZOOM = 2000;
/** Radians per CSS pixel. */
const TURN_SPEED = 0.008;
const CLICK_DISTANCE = 4;
/** How long the camera takes to another view, so that one sees which way it goes. */
const GLIDE_MS = 260;

const prefersNoMotion = () => window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false;

/** Upside down, the model still turns the way the pointer goes. */
const sideOf = (pitch: number) => (Math.cos(pitch) < -1e-9 ? -1 : 1);

/** Placed meshes sorted by mesh, so that each mesh is drawn once for all. */
interface Batch {
  mesh: number;
  /** Which one it is of those in its block. */
  inBlock: number;
  /** Where its block is on the GPU. A mesh with nothing in it can name any block. */
  place: Place | undefined;
  first: number;
  count: number;
  /** How many of them are in the view and shown, see `cull`. */
  seen: number;
  /** Some of them are hidden. */
  hasHidden: boolean;
  /** Diagonal of the largest one. */
  size: number;
  /** The box around all of them, in the scene. */
  center: Vec3;
  half: Vec3;
  /** One can see through some of it. */
  isGlass: boolean;
}

/** What is at a point of the view: the node, and where in the model that point is. */
export interface Found {
  node: number;
  at: Vec3;
  /** The mesh there, and its place. */
  mesh: number;
  matrix: Float32Array;
}

interface Detail {
  /** Parts below these sizes in pixels are left out. */
  face: number;
  edge: number;
  /** How simple parts can be, see {@link SimpleVersions.find}; 0 for what is in the file. */
  error: number;
}
const FULL_DETAIL: Detail = { face: 0.5, edge: 12, error: 0 };
const DEPTH_SLICES = 32;
/** In triangles. An edge line is about as much work as four of them. */
const drawCost = (part: 0 | 2, count: number, placed: number) => DRAW_COST + (part ? 2 * count : count / 3) * placed;
/** Placed triangles that every GPU draws in time, whatever their size. */
const LARGE_MODEL = 1e6;
/** Selected triangles that are drawn a second and a third time, to show them behind others. */
const MOST_THROUGH = 2e6;
/** The first picture of a model comes before what is only needed later. */
const WARM_MS = 200;
/** Leaves time for others in between. */
const MARK_MS = 20;
/** How often the zoom is told while it changes. */
const TELL_MS = 100;

/**
 * WebGL2 view of a 3D model: shaded faces, edge lines, part visibility and
 * selection. Draws only when something changed.
 *
 * A view can be given another one, whose geometry it then shows: both use the
 * same buffers on the GPU, so that a second view costs next to nothing.
 */
export class ModelView {
  readonly canvas: HTMLCanvasElement;
  private readonly gl: WebGL2RenderingContext;
  private readonly surface: Surface;
  private readonly listening = new AbortController();
  private readonly resizeObserver: ResizeObserver;
  private scene: ModelScene | null = null;
  private batches: Batch[] = [];
  /** Node of each placed mesh, in drawing order. */
  private nodeOf: Uint32Array = new Uint32Array(0);
  private states = new Uint8Array(0);
  /** Where each is, as in the texture. */
  private places: Float32Array = new Float32Array(0);
  private readonly geometry: Geometry;
  /** In the texture with the first placed mesh of each mesh: where those of a pool start. */
  private readonly meshesOf = new Map<Pool, number>();
  /** For the small parts of a large model while it moves. */
  private readonly simple: SimpleVersions;
  /** For the whole of a large model, once it is at rest. */
  private readonly slow: SlowPicture;
  /** For a view beside another one, whose canvas is the one that WebGL draws on. */
  private readonly flat: CanvasRenderingContext2D | null;
  /** Those with selected parts, if they are few enough to be drawn again. */
  private selectedBatches: Batch[] = [];
  /** Something was left out of the last picture, or drawn in a simple version. */
  private isRough = false;
  private isWhole = false;
  private isLarge = false;
  private readonly pace = new Pace();
  private paceFrame = 0;
  /** The user has chosen what to look at. */
  private isCameraOwn = false;
  private instanceTexture: WebGLTexture | null = null;
  private stateTexture: WebGLTexture | null = null;
  private firstTexture: WebGLTexture | null = null;
  private seenTexture: WebGLTexture | null = null;
  /** By the number of a mesh in the pools, the first placed one with it; as in the texture. */
  private firsts = new Uint32Array(0);
  /** The placed meshes in the view, of those of which only some are. */
  private seen = new Uint32Array(0);
  /** Half the diagonal of each placed mesh. */
  private radii = new Float32Array(0);
  private pickTarget: WebGLFramebuffer | null = null;
  private pickTextures: WebGLTexture[] = [];
  private pickDepth: WebGLRenderbuffer | null = null;
  private colors!: { background: Vec3; part: Vec3; edge: Vec3; accent: Vec3 };
  private showEdges = true;
  /** The camera on its way to another view. `end` is called when it is there. */
  private glide: { from: Camera; to: Camera; started: number; end: () => void } | null = null;
  private glideFrame = 0;
  /** What the model turns around while it is dragged, and which way. */
  private turning: { pivot: Vec3; side: number } | null = null;
  /** The middle of the selected parts. */
  private selectedAt: Vec3 | null = null;
  private camera: Camera = { yaw: 0, pitch: 0, target: [0, 0, 0], scale: 1 };
  private fitScale = 1;
  private cssWidth = 1;
  private cssHeight = 1;
  private dpr = 1;
  private frame = 0;
  private contextLost = false;
  private destroyed = false;
  private readonly pointers = new Map<number, { x: number; y: number }>();
  private pressed: { x: number; y: number; found: Found | null } | null = null;
  /** The camera has changed since this was last told. */
  private isUntold = false;
  private toldZoom = 0;
  private zoomTimer = 0;
  private warmTimer = 0;
  private markTimer = 0;
  /** Told after each picture, for what others draw over it. */
  private readonly followers = new Set<() => void>();
  /** Gets the clicks instead of `onPick`. */
  private clicks: ((at: { x: number; y: number }) => void) | null = null;

  constructor(
    container: HTMLElement,
    palette: ModelPalette,
    private readonly events: {
      onZoom?: (zoom: number) => void;
      onPick?: (node: number | null) => void;
      /** The model is seen from another side. */
      onTurn?: (yaw: number, pitch: number) => void;
      /** The model starts to turn around this point of the view, in CSS pixels, or stops. */
      onPivot?: (at: { x: number; y: number } | null) => void;
    } = {},
    private readonly main: ModelView | null = null,
  ) {
    this.surface = main?.surface ?? takeSurface();
    this.gl = this.surface.gl;
    this.canvas = this.surface.canvas;
    this.flat = null;
    if (main) {
      this.canvas = document.createElement('canvas');
      this.canvas.className = 'uv-model-canvas';
      this.canvas.setAttribute('aria-hidden', 'true');
      this.flat = this.canvas.getContext('2d', { alpha: false });
    }
    this.geometry = main?.geometry ?? new Geometry(this.gl);
    this.simple = main?.simple ?? new SimpleVersions(this.geometry);
    this.slow = new SlowPicture(this.gl);
    container.appendChild(this.canvas);
    this.setPalette(palette);
    this.bindInput();
    this.resizeObserver = new ResizeObserver(() => this.resize());
    this.resizeObserver.observe(container);
    this.resize();
    this.sizeCanvas(); // takes the GPU a moment, while the worker still reads
  }

  // ── Scene ────────────────────────────────────────────────────────────────

  /** `from` is the yaw and pitch to look from. */
  setScene(scene: ModelScene, from: readonly [number, number] = STANDARD_VIEWS.Isometric): void {
    this.finishGlide();
    this.scene = scene;
    this.isWhole = false;
    this.selectedAt = null;
    this.upload();
    [this.camera.yaw, this.camera.pitch] = from;
    this.fit();
    this.renderNow();
  }

  /** The same scene with more parts in it. What the user looks at stays in place. */
  growScene(scene: ModelScene): void {
    this.finishGlide();
    const centerOf = (b: number[]) => [(b[0] + b[3]) / 2, (b[1] + b[4]) / 2, (b[2] + b[5]) / 2];
    const before = centerOf(this.scene?.info.bounds ?? scene.info.bounds);
    const after = centerOf(scene.info.bounds);
    this.scene = scene;
    this.isWhole = false;
    this.upload();
    if (this.isCameraOwn) {
      const move = (at: Vec3) => at.map((v, k) => v + before[k] - after[k]) as Vec3;
      this.camera.target = move(this.camera.target);
      if (this.turning) this.turning.pivot = move(this.turning.pivot);
      if (this.pressed?.found) this.pressed.found.at = move(this.pressed.found.at);
      this.fitScale = fitModelScale(this.half(), this.basis(), this.cssWidth, this.cssHeight);
      this.changed();
    } else this.fit();
  }

  /** No more parts come: a large model can be made ready for being moved. */
  finishScene(): void {
    this.isWhole = true;
    if (!this.scene || this.main || this.contextLost || this.destroyed) return;
    clearTimeout(this.warmTimer);
    clearTimeout(this.markTimer);
    this.warmTimer = window.setTimeout(this.warmUp, WARM_MS);
    this.markTimer = window.setTimeout(this.markNext, WARM_MS);
    if (!this.isLarge) return;
    const counts = new Map(this.batches.map(({ mesh, count }) => [mesh, count]));
    this.simple.make(
      this.scene,
      (mesh) => counts.get(mesh) ?? 0,
      () => {
        this.drawProbe(this.cssWidth / 2, this.cssHeight / 2);
        this.requestRender();
      },
    );
  }

  /** The GPU takes a while when it uses something for the first time: now, and not when the user turns the model. */
  private warmUp = () => {
    if (this.pace.isMoving) {
      this.warmTimer = window.setTimeout(this.warmUp, WARM_MS);
      return;
    }
    this.drawProbe(this.cssWidth / 2, this.cssHeight / 2);
    const { gl, scene } = this;
    const { programs } = this.surface;
    if (!this.isLarge || !scene || scene.info.transparent || programs.opaque || this.contextLost) return;
    const program = createProgram(gl, FACE_VS, faceFs(false));
    programs.opaque = { program, u: uniforms(gl, program, FACE_UNIFORMS) };
  };

  /** Makes the model faster to draw, a little at a time. */
  private markNext = () => {
    if (this.contextLost || this.destroyed) return;
    if (this.pace.isMoving || this.geometry.markNext()) this.markTimer = window.setTimeout(this.markNext, MARK_MS);
  };

  setPalette(palette: ModelPalette): void {
    this.colors = {
      background: parseColor(palette.background),
      part: parseColor(palette.part),
      edge: parseColor(palette.edge),
      accent: parseColor(palette.accent),
    };
    this.requestRender();
  }

  setEdges(visible: boolean): void {
    this.showEdges = visible;
    this.requestRender();
  }

  /** Show, hide and highlight parts; `shown` and `selected` are asked per node. */
  setParts(shown: (node: number) => boolean, selected: (node: number) => boolean): void {
    for (let i = 0; i < this.nodeOf.length; i++) {
      const node = this.nodeOf[i];
      this.states[i] = !shown(node) ? HIDDEN : selected(node) ? SELECTED : SHOWN;
    }
    const isSelected = this.scene?.info.nodes.map((_, node) => selected(node)) ?? [];
    const box = isSelected.includes(true) ? boxOf(this.scene!, isSelected) : null;
    this.selectedAt = box && ([0, 1, 2].map((k) => (box[k] + box[k + 3]) / 2) as Vec3);
    this.markBatches();
    this.uploadStates();
    this.requestRender();
  }

  /** Notes which batches have selected or hidden parts. */
  private markBatches() {
    for (const batch of this.batches) {
      const { first, count } = batch;
      batch.hasHidden = this.states.subarray(first, first + count).includes(HIDDEN);
    }
    const isSelected = ({ first, count }: Batch) => this.states.subarray(first, first + count).includes(SELECTED);
    const found = this.selectedAt ? this.batches.filter(isSelected) : [];
    const triangles = found.reduce((sum, { mesh, count }) => sum + (this.scene!.info.meshes[mesh][1] / 3) * count, 0);
    this.selectedBatches = triangles <= MOST_THROUGH ? found : [];
  }

  private releaseInstances() {
    const gl = this.gl;
    gl.deleteTexture(this.instanceTexture);
    gl.deleteTexture(this.stateTexture);
    gl.deleteTexture(this.firstTexture);
    gl.deleteTexture(this.seenTexture);
    this.instanceTexture = this.stateTexture = this.firstTexture = this.seenTexture = null;
  }

  private releaseBuffers() {
    const gl = this.gl;
    if (!this.main) {
      this.simple.keep(new Set());
      this.geometry.keep(new Set(), () => []);
    }
    this.releaseInstances();
    this.slow.release();
    gl.deleteFramebuffer(this.pickTarget);
    for (const texture of this.pickTextures) gl.deleteTexture(texture);
    gl.deleteRenderbuffer(this.pickDepth);
    this.forgetBuffers();
  }

  private forgetBuffers() {
    if (!this.main) {
      this.geometry.forget();
      this.simple.forget();
    }
    this.slow.forget();
    this.pickTextures = [];
    this.instanceTexture = this.stateTexture = this.firstTexture = this.seenTexture = null;
    this.pickTarget = null;
    this.pickDepth = null;
  }

  private upload() {
    const scene = this.scene;
    if (!this.main && scene) {
      const blocks = new Set(scene.blocks);
      const inBlocks = meshesByBlock(scene);
      const meshes = new Map(scene.blocks.map((block, i) => [block, inBlocks[i]]));
      this.simple.keep(blocks);
      this.geometry.keep(blocks, (block) => meshes.get(block)!);
    }
    this.releaseInstances();
    if (scene) this.uploadInstances(scene);
  }

  private texture(internal: number, format: number, type: number, texels: number, data: ArrayBufferView) {
    const gl = this.gl;
    const texture = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    const height = Math.max(1, Math.ceil(texels / TEXTURE_WIDTH));
    gl.texImage2D(gl.TEXTURE_2D, 0, internal, TEXTURE_WIDTH, height, 0, format, type, data);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    return texture;
  }

  private uploadInstances(scene: ModelScene) {
    const { matrices, links, info, blocks } = scene;
    const count = links.length / LINK_SIZE;
    const places = blocks.map((block) => this.geometry.placeOf(block));
    this.meshesOf.clear();
    let meshes = 0;
    for (const place of places) {
      if (!place || this.meshesOf.has(place.pool)) continue;
      this.meshesOf.set(place.pool, meshes);
      meshes += place.pool.meshes;
    }
    // A counting sort by mesh.
    const starts = new Uint32Array(info.meshes.length + 1);
    for (let i = 0; i < count; i++) starts[links[i * LINK_SIZE] + 1]++;
    for (let m = 0; m < info.meshes.length; m++) starts[m + 1] += starts[m];
    const low = new Float32Array(info.meshes.length * 3).fill(Infinity);
    const high = new Float32Array(info.meshes.length * 3).fill(-Infinity);
    const sizes = new Float32Array(info.meshes.length);
    const radii = new Float32Array(count);
    for (let i = 0; i < count; i++) {
      const mesh = links[i * LINK_SIZE];
      const half = info.meshes[mesh];
      let size = 0;
      for (let k = 0; k < 3; k++) {
        const at = i * MATRIX_SIZE + 4 * k;
        const reach =
          Math.abs(matrices[at]) * half[4] + Math.abs(matrices[at + 1]) * half[5] + Math.abs(matrices[at + 2]) * half[6];
        low[mesh * 3 + k] = Math.min(low[mesh * 3 + k], matrices[at + 3] - reach);
        high[mesh * 3 + k] = Math.max(high[mesh * 3 + k], matrices[at + 3] + reach);
        size += 4 * reach * reach;
      }
      radii[i] = Math.sqrt(size) / 2;
      sizes[mesh] = Math.max(sizes[mesh], Math.sqrt(size));
    }
    const glass = this.glassOf(scene);
    const inBlocks = new Map<number, number>();
    this.batches = info.meshes
      .map(({ 1: indices, 3: points, 7: block }, mesh) => {
        const inBlock = inBlocks.get(block) ?? 0;
        inBlocks.set(block, inBlock + 1);
        const ends = [0, 1, 2].map((k) => [low[mesh * 3 + k], high[mesh * 3 + k]]);
        return {
          mesh,
          inBlock,
          place: indices + points > 0 ? places[block] : undefined,
          first: starts[mesh],
          count: starts[mesh + 1] - starts[mesh],
          seen: starts[mesh + 1] - starts[mesh],
          hasHidden: false,
          size: sizes[mesh],
          center: ends.map(([a, b]) => (a + b) / 2) as Vec3,
          half: ends.map(([a, b]) => (b - a) / 2) as Vec3,
          isGlass: glass[mesh] === 1,
        };
      })
      .filter((batch) => batch.count > 0);
    this.isLarge = this.batches.reduce((sum, { mesh, count }) => sum + (info.meshes[mesh][1] / 3) * count, 0) > LARGE_MODEL;

    const rows = (texels: number) => Math.max(1, Math.ceil(texels / TEXTURE_WIDTH));
    this.firsts = new Uint32Array(rows(meshes) * TEXTURE_WIDTH);
    for (const batch of this.batches) if (batch.place) this.firsts[this.numberOf(batch.place, batch)] = batch.first;
    this.seen = new Uint32Array(rows(count) * TEXTURE_WIDTH);
    this.radii = new Float32Array(count);
    const data = new Float32Array(rows(count * INSTANCE_TEXELS) * TEXTURE_WIDTH * 4);
    const previous = this.states;
    const keep = previous.length >= count && this.nodeOf.length === count;
    this.nodeOf = new Uint32Array(count);
    this.states = new Uint8Array(rows(count) * TEXTURE_WIDTH);
    for (let i = 0; i < count; i++) {
      const slot = starts[links[i * LINK_SIZE]]++;
      const at = slot * INSTANCE_TEXELS * 4;
      data.set(matrices.subarray(i * MATRIX_SIZE, (i + 1) * MATRIX_SIZE), at);
      const color = links[i * LINK_SIZE + 2];
      for (let k = 0; k < 4; k++) data[at + MATRIX_SIZE + k] = ((color >>> (8 * k)) & 255) / 255;
      this.nodeOf[slot] = links[i * LINK_SIZE + 1];
      this.states[slot] = SHOWN;
      this.radii[slot] = radii[i];
    }
    this.places = data;
    if (keep) this.states.set(previous.subarray(0, count));
    this.markBatches();
    const gl = this.gl;
    this.instanceTexture = this.texture(gl.RGBA32F, gl.RGBA, gl.FLOAT, count * INSTANCE_TEXELS, data);
    this.stateTexture = this.texture(gl.R8UI, gl.RED_INTEGER, gl.UNSIGNED_BYTE, count, this.states);
    this.firstTexture = this.texture(gl.R32UI, gl.RED_INTEGER, gl.UNSIGNED_INT, meshes, this.firsts);
    this.seenTexture = this.texture(gl.R32UI, gl.RED_INTEGER, gl.UNSIGNED_INT, count, this.seen);
  }

  /** The number of a mesh in the pools of this view. */
  private numberOf({ pool, mesh }: Place, { inBlock }: Batch): number {
    return this.meshesOf.get(pool)! + mesh + inBlock;
  }

  /** Per mesh 1 if one can see through a part with it. Only those are drawn a second time. */
  private glassOf({ links, info, blocks }: ModelScene): Uint8Array {
    const glass = new Uint8Array(info.meshes.length);
    if (!info.transparent) return glass;
    const inBlocks = meshesByBlock({ blocks, info });
    const found = blocks.map((block, i) => glassMeshes(block, inBlocks[i]));
    for (let i = 0; i < links.length; i += LINK_SIZE) {
      const alpha = links[i + 2] >>> 24;
      const { 0: first, 7: block } = info.meshes[links[i]];
      if (isGlass(alpha) || (alpha === 0 && found[block].has(first))) glass[links[i]] = 1;
    }
    return glass;
  }

  private uploadStates() {
    if (!this.stateTexture) return;
    const gl = this.gl;
    gl.bindTexture(gl.TEXTURE_2D, this.stateTexture);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    const height = this.states.length / TEXTURE_WIDTH;
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, TEXTURE_WIDTH, height, gl.RED_INTEGER, gl.UNSIGNED_BYTE, this.states);
  }

  // ── Camera ───────────────────────────────────────────────────────────────

  private half(): Vec3 {
    const b = this.scene?.info.bounds ?? [0, 0, 0, 1, 1, 1];
    return [(b[3] - b[0]) / 2, (b[4] - b[1]) / 2, (b[5] - b[2]) / 2];
  }

  private basis({ yaw, pitch }: Camera = this.camera) {
    return cameraBasis(yaw, pitch, this.scene?.info.yUp ?? false);
  }

  get zoom(): number {
    return this.camera.scale / this.fitScale;
  }

  /** The yaw and pitch the model is seen from. */
  get direction(): [number, number] {
    const { yaw, pitch } = this.glide?.to ?? this.camera;
    return [yaw, pitch];
  }

  setView(view: StandardView): void {
    const [yaw, pitch] = STANDARD_VIEWS[view];
    this.lookFrom(yaw, pitch);
  }

  /** Turns to a view and shows the whole model. */
  lookFrom(yaw: number, pitch: number): void {
    const { camera } = this;
    const to: Camera = {
      yaw: nearestAngle(camera.yaw, yaw),
      pitch: nearestAngle(camera.pitch, pitch),
      target: [0, 0, 0],
      scale: 1,
    };
    to.scale = fitModelScale(this.half(), this.basis(to), this.cssWidth, this.cssHeight);
    this.glideTo(to, () => this.fit());
  }

  /** Moves smoothly to the whole model, from the same side. */
  showAll(): void {
    this.lookFrom(...this.direction);
  }

  /** Brings some nodes to the middle, with what is around them. */
  showNodes(isWanted: readonly boolean[]): void {
    const box = this.scene && boxOf(this.scene, isWanted);
    if (!box) return;
    const half = [0, 1, 2].map((k) => (box[k + 3] - box[k]) / 2) as Vec3;
    const [yaw, pitch] = this.direction;
    const to: Camera = { yaw, pitch, target: [0, 1, 2].map((k) => (box[k] + box[k + 3]) / 2) as Vec3, scale: 1 };
    const scale = fitModelScale(half, this.basis(to), this.cssWidth, this.cssHeight, 0.25);
    to.scale = Math.min(Math.max(scale, this.fitScale), this.fitScale * MAX_ZOOM);
    this.glideTo(to);
  }

  /** Turns by an angle in radians, as with a key. */
  turnTo(right: number, up: number): void {
    const { yaw, pitch, target, scale } = this.glide?.to ?? this.camera;
    const to: Camera = { yaw: yaw + right * sideOf(pitch), pitch: pitch + up, target, scale };
    const pivot = this.selectedAt ?? target;
    to.target = targetAround(pivot, target, this.basis({ ...to, yaw, pitch }), this.basis(to));
    this.glideTo(to);
  }

  private glideTo(to: Camera, end: () => void = () => undefined) {
    this.glide = { from: { ...this.camera }, to, started: performance.now(), end };
    cancelAnimationFrame(this.glideFrame);
    if (prefersNoMotion()) this.finishGlide();
    else this.glideFrame = requestAnimationFrame(this.keepGliding);
  }

  private keepGliding = () => {
    if (!this.glide) return;
    const { from, to, started } = this.glide;
    const share = Math.min((performance.now() - started) / GLIDE_MS, 1);
    if (share === 1) {
      this.finishGlide();
      return;
    }
    const eased = share * share * (3 - 2 * share);
    const between = (a: number, b: number) => a + (b - a) * eased;
    this.camera = {
      yaw: between(from.yaw, to.yaw),
      pitch: between(from.pitch, to.pitch),
      target: from.target.map((v, k) => between(v, to.target[k])) as Vec3,
      scale: from.scale * (to.scale / from.scale) ** eased,
    };
    this.moved();
    this.glideFrame = requestAnimationFrame(this.keepGliding);
  };

  /** The camera is at once where it was going to. */
  private finishGlide() {
    const { glide } = this;
    if (!glide) return;
    this.stopGlide();
    this.camera = glide.to;
    this.moved();
    glide.end();
  }

  /** The user takes over. */
  private stopGlide() {
    cancelAnimationFrame(this.glideFrame);
    this.glide = null;
  }

  fit(): void {
    this.fitScale = fitModelScale(this.half(), this.basis(), this.cssWidth, this.cssHeight);
    this.camera.scale = this.fitScale;
    this.camera.target = [0, 0, 0];
    this.isCameraOwn = false;
    this.changed();
  }

  zoomBy(factor: number, px = this.cssWidth / 2, py = this.cssHeight / 2): void {
    this.stopGlide();
    const scale = Math.min(Math.max(this.camera.scale * factor, this.fitScale * MIN_ZOOM), this.fitScale * MAX_ZOOM);
    // The point under the pointer stays where it is.
    const shift = 1 / this.camera.scale - 1 / scale;
    this.moveTarget((px - this.cssWidth / 2) * shift, (this.cssHeight / 2 - py) * shift);
    this.camera.scale = scale;
    this.moved();
  }

  panBy(dx: number, dy: number): void {
    this.stopGlide();
    this.moveTarget(-dx / this.camera.scale, dy / this.camera.scale);
    this.moved();
  }

  /** Turns as far as the pointer moved, around the point that {@link startTurn} found. */
  turnBy(dx: number, dy: number): void {
    this.stopGlide();
    const { camera, turning } = this;
    const before = this.basis();
    camera.yaw -= dx * TURN_SPEED * (turning?.side ?? sideOf(camera.pitch));
    camera.pitch += dy * TURN_SPEED;
    if (turning) camera.target = targetAround(turning.pivot, camera.target, before, this.basis());
    this.moved();
  }

  /**
   * From now on the model turns around the point of it that was pressed, else
   * around the selected part, else around the middle of the view.
   */
  private startTurn(pressed: Found | null) {
    this.stopGlide();
    const pivot = pressed?.at ?? this.selectedAt ?? this.camera.target;
    this.turning = { pivot, side: sideOf(this.camera.pitch) };
    const { right, up } = this.basis();
    const offset = pivot.map((v, k) => v - this.camera.target[k]) as Vec3;
    const { scale } = this.camera;
    this.events.onPivot?.({
      x: this.cssWidth / 2 + dot(offset, right) * scale,
      y: this.cssHeight / 2 - dot(offset, up) * scale,
    });
  }

  private endTurn() {
    if (!this.turning) return;
    this.turning = null;
    this.events.onPivot?.(null);
  }

  private moveTarget(right: number, up: number) {
    const basis = this.basis();
    this.camera.target = this.camera.target.map((v, k) => v + basis.right[k] * right + basis.up[k] * up) as Vec3;
  }

  /** The user moves the model. */
  private moved() {
    this.isCameraOwn = true;
    this.hurry();
    this.changed();
  }

  /** The next pictures come one after the other: a large model is drawn in a simpler way. */
  private hurry() {
    if (this.isLarge && this.pace.move(performance.now())) this.paceFrame = requestAnimationFrame(this.keepPace);
  }

  /** Runs in each frame of a movement. */
  private keepPace = () => {
    if (this.pace.frame(performance.now())) this.paceFrame = requestAnimationFrame(this.keepPace);
    else if (this.isRough) this.drawAll(); // at rest: with all there is
  };

  private changed() {
    this.isUntold = true;
    this.requestRender();
  }

  /** Once per picture at most: a mouse can move more often. */
  private tell() {
    if (!this.isUntold) return;
    this.isUntold = false;
    this.events.onTurn?.(this.camera.yaw, this.camera.pitch);
    for (const follower of this.followers) follower();
    if (this.zoomTimer) return;
    const tellZoom = () => {
      this.zoomTimer = 0;
      this.toldZoom = performance.now();
      this.events.onZoom?.(this.zoom);
    };
    const wait = this.toldZoom + TELL_MS - performance.now();
    if (wait > 0) this.zoomTimer = window.setTimeout(tellZoom, wait);
    else tellZoom();
  }

  // ── For what is drawn over the model ─────────────────────────────────────

  /** Calls `follower` whenever the camera or the size of the view has changed. Gives the way to end that. */
  follow(follower: () => void): () => void {
    this.followers.add(follower);
    return () => this.followers.delete(follower);
  }

  /** From now on a click tells where it was, and selects nothing. Gives the way to end that. */
  takeClicks(clicks: (at: { x: number; y: number }) => void): () => void {
    this.clicks = clicks;
    return () => {
      if (this.clicks === clicks) this.clicks = null;
    };
  }

  /** What is at a point of the view, in CSS pixels. */
  find(x: number, y: number): Found | null {
    return this.probe(x, y);
  }

  /** Where a point of the scene is in the view, in CSS pixels; `near` is larger the closer it is. */
  project(p: Vec3): { x: number; y: number; near: number } {
    const { right, up, back } = this.basis();
    const { scale, target } = this.camera;
    const off: Vec3 = [p[0] - target[0], p[1] - target[1], p[2] - target[2]];
    return { x: this.cssWidth / 2 + dot(off, right) * scale, y: this.cssHeight / 2 - dot(off, up) * scale, near: dot(off, back) };
  }

  /** The point of the scene that is seen at a place of the view, in the plane through its middle, and the way to the viewer. */
  sight(x: number, y: number): { from: Vec3; back: Vec3 } {
    const { right, up, back } = this.basis();
    const { scale, target } = this.camera;
    const [across, above] = [(x - this.cssWidth / 2) / scale, (this.cssHeight / 2 - y) / scale];
    return { from: target.map((v, k) => v + right[k] * across + up[k] * above) as Vec3, back };
  }

  /** CSS pixels per millimetre, and the size of the view. */
  get frameSize(): { scale: number; width: number; height: number } {
    return { scale: this.camera.scale, width: this.cssWidth, height: this.cssHeight };
  }

  // ── Rendering ────────────────────────────────────────────────────────────

  private resize() {
    const rect = this.canvas.parentElement?.getBoundingClientRect();
    if (!rect) return;
    this.finishGlide();
    const isNew = rect.width !== this.cssWidth || rect.height !== this.cssHeight;
    const zoom = this.zoom;
    this.cssWidth = Math.max(1, rect.width);
    this.cssHeight = Math.max(1, rect.height);
    this.dpr = Math.min(window.devicePixelRatio || 1, 2);
    if (this.scene) {
      if (isNew) this.hurry(); // such as while the edge between two panels is dragged
      this.sizeCanvas();
      this.fitScale = fitModelScale(this.half(), this.basis(), this.cssWidth, this.cssHeight);
      this.camera.scale = this.fitScale * zoom;
      this.isUntold = true;
    }
    this.renderNow();
  }

  /**
   * The drawing buffer is at least as big as the window and never shrinks: a
   * new size makes the GPU allocate a buffer, which takes 20–30 ms. The view
   * draws into its top-left corner and the host hides the rest.
   */
  private sizeCanvas() {
    const { canvas, dpr } = this;
    const width = Math.ceil(Math.max(this.cssWidth, window.innerWidth) * dpr);
    const height = Math.ceil(Math.max(this.cssHeight, window.innerHeight) * dpr);
    if (canvas.width < width) canvas.width = width;
    if (canvas.height < height) canvas.height = height;
    canvas.style.width = `${canvas.width / dpr}px`;
    canvas.style.height = `${canvas.height / dpr}px`;
  }

  /** The size of the view in pixels of the screen. One that is only seen in part is drawn too: it would stay black. */
  private pixels(): [number, number] {
    return [Math.max(1, Math.ceil(this.cssWidth * this.dpr)), Math.max(1, Math.ceil(this.cssHeight * this.dpr))];
  }

  /** Where another view of this size can draw on the canvas of this one, from the top left: beside what is seen of it. */
  private room(width: number, height: number): [number, number] {
    const { canvas, dpr } = this;
    const [ownWidth, ownHeight] = this.pixels();
    if (ownWidth + width <= canvas.width && height <= canvas.height) return [ownWidth, 0];
    if (ownHeight + height > canvas.height || width > canvas.width) {
      canvas.width = Math.max(canvas.width, width);
      canvas.height = Math.max(canvas.height, ownHeight + height);
      canvas.style.width = `${canvas.width / dpr}px`;
      canvas.style.height = `${canvas.height / dpr}px`;
      this.renderNow(); // a new size empties it
    }
    return [0, ownHeight];
  }

  requestRender(): void {
    if (this.frame || this.destroyed) return;
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      if (this.pace.isMoving && this.pace.isBusy) this.requestRender();
      else this.renderNow();
    });
  }

  /** Tells when the GPU has done all that it was given so far. */
  private fence(): () => boolean {
    const { gl } = this;
    const fence = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
    gl.flush();
    return () => {
      if (fence && gl.clientWaitSync(fence, 0, 0) === gl.TIMEOUT_EXPIRED) return false;
      gl.deleteSync(fence);
      return true;
    };
  }

  private use(program: WebGLProgram, u: Uniforms) {
    const gl = this.gl;
    const { right, up, back } = this.basis();
    const { scale, target } = this.camera;
    gl.useProgram(program);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this.instanceTexture);
    gl.activeTexture(gl.TEXTURE1);
    gl.bindTexture(gl.TEXTURE_2D, this.stateTexture);
    gl.activeTexture(gl.TEXTURE2);
    gl.bindTexture(gl.TEXTURE_2D, this.firstTexture);
    gl.activeTexture(gl.TEXTURE3);
    gl.bindTexture(gl.TEXTURE_2D, this.seenTexture);
    gl.activeTexture(gl.TEXTURE0);
    gl.uniform1i(u.uInstances, 0);
    gl.uniform1i(u.uStates, 1);
    if (u.uFirsts) {
      gl.uniform1i(u.uFirsts, 2);
      gl.uniform1i(u.uSeen, 3);
      gl.uniform1i(u.uPlaced, this.nodeOf.length);
    }
    gl.uniformMatrix3fv(u.uAxes, false, [...right, ...up, ...back]);
    gl.uniform3fv(u.uTarget, target);
    // Parts the file hides can lie outside the model's bounds: leave room.
    gl.uniform3f(u.uScale, (2 * scale) / this.cssWidth, (2 * scale) / this.cssHeight, 1 / (this.radius() * 4));
  }

  private radius(): number {
    return Math.max(Math.hypot(...this.half()), 1e-6);
  }

  /**
   * Tells which batches can be seen: those of at least `least` pixels and, at
   * least in part, inside a box of the view. That is given in CSS pixels around its centre.
   */
  private visible(least: number, [x0, y0, x1, y1]: readonly number[]): (batch: Batch) => boolean {
    const { right, up } = this.basis();
    const { scale, target } = this.camera;
    const smallest = least / (scale * this.dpr);
    const isInside = ({ center, half }: Batch, axis: Vec3, from: number, to: number) => {
      const at = (center[0] - target[0]) * axis[0] + (center[1] - target[1]) * axis[1] + (center[2] - target[2]) * axis[2];
      const reach = half[0] * Math.abs(axis[0]) + half[1] * Math.abs(axis[1]) + half[2] * Math.abs(axis[2]);
      return (at + reach) * scale >= from - 1 && (at - reach) * scale <= to + 1;
    };
    return (batch) => batch.size >= smallest && isInside(batch, right, x0, x1) && isInside(batch, up, y0, y1);
  }

  /**
   * Of the parts with the same mesh, finds those in the view that are shown:
   * after zooming in on one of many screws, the others need not be drawn.
   */
  private cull(): void {
    const { firsts, seen, places, radii, states } = this;
    const { right, up } = this.basis();
    const { scale, target } = this.camera;
    const isVisible = this.visible(0, this.wholeView());
    const sides = [
      { axis: right, reach: this.cssWidth / 2 / scale },
      { axis: up, reach: this.cssHeight / 2 / scale },
    ];
    const isInside = ({ center, half }: Batch) =>
      sides.every(({ axis, reach }) => {
        const at = (center[0] - target[0]) * axis[0] + (center[1] - target[1]) * axis[1] + (center[2] - target[2]) * axis[2];
        return Math.abs(at) + half[0] * Math.abs(axis[0]) + half[1] * Math.abs(axis[1]) + half[2] * Math.abs(axis[2]) <= reach;
      });
    const edge = 1 / scale; // lines at the edge of the view are a pixel wide
    let listed = 0;
    let isChanged = false;
    for (const batch of this.batches) {
      if (batch.count === 1 && !batch.hasHidden && batch.seen === 1) continue;
      const { place } = batch;
      if (!place || !isVisible(batch)) continue;
      let { first } = batch;
      batch.seen = batch.count;
      if (batch.hasHidden || !isInside(batch)) {
        const start = listed;
        for (let slot = first; slot < first + batch.count; slot++) {
          if (states[slot] === HIDDEN) continue;
          const at = slot * INSTANCE_TEXELS * 4;
          const x = places[at + 3] - target[0];
          const y = places[at + 7] - target[1];
          const z = places[at + 11] - target[2];
          const radius = radii[slot] + edge;
          if (Math.abs(x * right[0] + y * right[1] + z * right[2]) > sides[0].reach + radius) continue;
          if (Math.abs(x * up[0] + y * up[1] + z * up[2]) > sides[1].reach + radius) continue;
          seen[listed++] = slot;
        }
        batch.seen = listed - start;
        if (batch.seen === batch.count) listed = start;
        else first = this.nodeOf.length + start;
      }
      const number = this.numberOf(place, batch);
      isChanged ||= firsts[number] !== first;
      firsts[number] = first;
    }
    if (isChanged) this.uploadNumbers(this.firstTexture, firsts, firsts.length);
    if (listed > 0) this.uploadNumbers(this.seenTexture, seen, listed);
  }

  private uploadNumbers(texture: WebGLTexture | null, numbers: Uint32Array, count: number) {
    const gl = this.gl;
    gl.bindTexture(gl.TEXTURE_2D, texture);
    const height = Math.ceil(count / TEXTURE_WIDTH);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, TEXTURE_WIDTH, height, gl.RED_INTEGER, gl.UNSIGNED_INT, numbers);
  }

  private wholeView(): number[] {
    return [-this.cssWidth / 2, -this.cssHeight / 2, this.cssWidth / 2, this.cssHeight / 2];
  }

  /**
   * How a large model is drawn while it moves: with ever simpler parts, and only
   * then without the smallest ones and their edges.
   */
  private detail(coarse: number): Detail {
    const left = Math.max(1, coarse / SIMPLEST);
    return { face: FULL_DETAIL.face * left, edge: FULL_DETAIL.edge * left, error: Math.min(coarse, SIMPLEST) };
  }

  /** What it takes to draw that, in triangles. */
  private costOf({ face, edge, error }: Detail): number {
    let cost = 0;
    for (const part of [0, 2] as const) {
      if (part && !this.showEdges) continue;
      const isVisible = this.visible(part ? edge : face, this.wholeView());
      for (const batch of this.batches) {
        const version = batch.seen > 0 && isVisible(batch) && this.versionOf(batch, part, error);
        if (version) cost += drawCost(part, version[1], batch.seen);
      }
    }
    return cost;
  }

  /** Sets the GPU up for one kind of thing to draw. */
  private startPass(pass: 'edges' | 'probe' | number): Uniforms {
    const gl = this.gl;
    const { face, faceU, opaque, edge, edgeU, pick, pickU } = this.surface.programs;
    const { part, accent, edge: edgeColor } = this.colors;
    const isOver = pass === GLASS || pass === THROUGH;
    if (isOver) gl.enable(gl.BLEND);
    else gl.disable(gl.BLEND);
    gl.depthMask(!isOver);
    gl.depthFunc(pass === THROUGH ? gl.GREATER : gl.LEQUAL);
    if (pass === 'probe') {
      this.use(pick, pickU);
      return pickU;
    }
    if (pass === 'edges') {
      this.use(edge, edgeU);
      gl.uniform3fv(edgeU.uEdge, edgeColor);
      gl.uniform3fv(edgeU.uAccent, accent);
      return edgeU;
    }
    const isOpaque = pass === SOLID && !this.scene!.info.transparent;
    const { program, u } = (isOpaque && opaque) || { program: face, u: faceU };
    this.use(program, u);
    gl.uniform3fv(u.uPart, part);
    gl.uniform1f(u.uPixel, 1 / this.camera.scale);
    gl.uniform3fv(u.uAccent, accent);
    gl.uniform1i(u.uPass, pass as number);
    return u;
  }

  /**
   * About from front to back, so that the GPU need not colour what others hide.
   * Meshes at about the same depth stay in their order: they can be drawn in one go.
   */
  private frontFirst(batches: readonly Batch[]): Batch[] {
    const { back } = this.basis();
    const reach = this.radius();
    const slices = Array.from({ length: DEPTH_SLICES }, (): Batch[] => []);
    for (const batch of batches) {
      const front = dot(batch.center, back) + batch.size / 2;
      const slice = Math.floor(((reach - front) / (2 * reach)) * DEPTH_SLICES);
      slices[Math.min(Math.max(slice, 0), DEPTH_SLICES - 1)].push(batch);
    }
    return slices.flat();
  }

  /** What to draw of a mesh: its faces (0) or its edges (2). */
  private versionOf(batch: Batch, part: 0 | 2, error: number): Version | null {
    const { blocks, info } = this.scene!;
    const { place } = batch;
    const mesh = info.meshes[batch.mesh];
    // Not there if the other view already shows another model.
    if (!mesh[part + 1] || !place || this.geometry.placeOf(blocks[mesh[7]]) !== place) return null;
    const pixels = batch.size * this.camera.scale * this.dpr;
    const version = error > 0 ? this.simple.find(blocks[mesh[7]], batch.inBlock, pixels / error, part) : null;
    if (version) return version[1] ? version : null;
    const { pool, index, point } = place;
    return part ? [point + mesh[2], mesh[3], pool.lines] : [index + mesh[0], mesh[1], pool.faces];
  }

  /**
   * Draws the faces or the edges of some batches. What is drawn with the same
   * arrays goes to the GPU together; in a rough picture also if others are between.
   */
  private *drawPass(
    pass: 'edges' | number,
    batches: readonly Batch[],
    least: number,
    error: number,
  ): Drawing {
    const { gl } = this;
    const { multi } = this.surface.programs;
    const part = pass === 'edges' ? 2 : 0;
    const isVisible = this.visible(least, this.wholeView());
    const inOrder = error === 0 || pass === GLASS;
    const lists: [DrawList, Pool][] = [];
    let u = this.startPass(pass);
    const draw = () => {
      for (const [list, pool] of lists) {
        const first = this.meshesOf.get(pool)!;
        gl.uniform1i(u.uMeshes, first);
        list.draw(gl, multi, (mesh) => gl.uniform1i(u.uFirst, mesh === null ? -1 : this.firsts[first + mesh]));
      }
      lists.length = 0;
    };
    let cost = 0;
    for (const batch of !inOrder && pass === SOLID ? this.frontFirst(batches) : batches) {
      if (batch.seen === 0 || !isVisible(batch)) continue;
      const version = this.versionOf(batch, part, error);
      if (!version) continue;
      const [first, count, list] = version;
      if (inOrder && lists.length > 0 && lists[0][0] !== list) draw();
      const { pool, mesh } = batch.place!;
      if (list.length === 0) lists.push([list, pool]);
      list.add(mesh + batch.inBlock, first, count, batch.seen);
      cost += drawCost(part, count, batch.seen);
      if (cost < STEP_COST) continue;
      draw();
      if (yield cost) u = this.startPass(pass);
      cost = 0;
    }
    draw();
    if (cost > 0) yield cost;
  }

  /** The whole picture. */
  private *drawing({ face, edge, error }: Detail): Drawing {
    const { batches, selectedBatches } = this;
    yield* this.drawPass(SOLID, batches, face, error);
    if (this.showEdges) yield* this.drawPass('edges', batches, edge, error);
    if (selectedBatches.length > 0) {
      yield* this.drawPass(THROUGH, selectedBatches, face, error);
      yield* this.drawPass(IN_FRONT, selectedBatches, face, error);
    }
    const glass = batches.filter((batch) => batch.isGlass);
    if (glass.length > 0) yield* this.drawPass(GLASS, glass, face, error);
  }

  /** Draws to the part of the canvas that this view has, and shows it. */
  private onScreen(draw: (corner: [number, number]) => void) {
    const gl = this.gl;
    const { canvas } = this.surface;
    const [width, height] = this.pixels();
    const [left, top] = this.main?.room(width, height) ?? [0, 0];
    const corner: [number, number] = [left, canvas.height - top - height];
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    gl.enable(gl.SCISSOR_TEST);
    gl.scissor(...corner, width, height);
    gl.viewport(...corner, width, height);
    draw(corner);
    gl.bindVertexArray(null);
    this.flat?.drawImage(canvas, left, top, width, height, 0, 0, width, height);
  }

  renderNow(): void {
    if (this.contextLost || this.destroyed || this.main?.destroyed) return;
    const gl = this.gl;
    const { scene } = this;
    this.slow.stop();
    this.tell();
    const isMoving = this.pace.isMoving;
    const isReady = this.isLarge && scene !== null && this.simple.areReady(scene.blocks);
    if (!isMoving && this.isLarge && this.isWhole && !isReady) {
      this.drawAll();
      return;
    }
    this.isRough = isMoving || isReady;
    let cost = 0;
    this.onScreen(() => {
      gl.depthMask(true);
      gl.clearColor(...this.colors.background, 1);
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
      if (!scene || !this.instanceTexture) return;
      this.cull();
      if (isMoving) this.pace.choose((coarse) => this.costOf(this.detail(coarse)));
      const drawing = this.drawing(this.isRough ? this.detail(this.pace.coarse) : FULL_DETAIL);
      for (let next = drawing.next(false); !next.done; next = drawing.next(false)) cost += next.value;
    });
    if (isMoving) this.pace.sent(performance.now(), cost, this.fence());
    if (!isMoving && isReady) this.drawAll();
  }

  /** What the view shows now, without what of the canvas is beside it. */
  picture(): Promise<ImageBitmap> {
    this.renderNow();
    return createImageBitmap(this.canvas, 0, 0, ...this.pixels());
  }

  /** Draws a large model with all there is. Until that is done, the last picture stays. */
  private drawAll() {
    if (this.contextLost || this.destroyed || !this.instanceTexture) return;
    this.isRough = true; // until it is there
    this.cull();
    this.slow.start(...this.pixels(), this.colors.background, this.drawing(FULL_DETAIL), (picture) => {
      const gl = this.gl;
      const { copy, copyU } = this.surface.programs;
      this.isRough = false;
      this.pace.expect(this.slow.perFrame);
      this.onScreen((corner) => {
        gl.useProgram(copy);
        gl.activeTexture(gl.TEXTURE0);
        gl.bindTexture(gl.TEXTURE_2D, picture);
        gl.uniform1i(copyU.uPicture, 0);
        gl.uniform2i(copyU.uCorner, ...corner);
        gl.disable(gl.BLEND);
        gl.disable(gl.DEPTH_TEST);
        gl.drawArrays(gl.TRIANGLES, 0, 3);
        gl.enable(gl.DEPTH_TEST);
      });
    });
  }

  /** Tells whether the box around a placed mesh is at a point of the view, in CSS pixels from its centre. */
  private near(x: number, y: number): (slot: number, mesh: number) => boolean {
    const { right, up } = this.basis();
    const { scale, target } = this.camera;
    const { places, states } = this;
    const { meshes } = this.scene!.info;
    const isAt = (at: number, half: MeshRange, axis: Vec3, wanted: number) => {
      let middle = 0;
      let reach = 0;
      for (let k = 0; k < 3; k++) middle += (places[at + 4 * k + 3] - target[k]) * axis[k];
      for (let j = 0; j < 3; j++) {
        let along = 0;
        for (let k = 0; k < 3; k++) along += places[at + 4 * k + j] * axis[k];
        reach += Math.abs(along) * half[4 + j];
      }
      return Math.abs(middle * scale - wanted) <= reach * scale + 2;
    };
    return (slot, mesh) => {
      const at = slot * INSTANCE_TEXELS * 4;
      return states[slot] !== HIDDEN && isAt(at, meshes[mesh], right, x) && isAt(at, meshes[mesh], up, y);
    };
  }

  /** Draws one point of the view, given in CSS pixels, with what is there instead of its colour. */
  private drawProbe(x: number, y: number): boolean {
    if (!this.scene || !this.instanceTexture || this.contextLost || this.destroyed) return false;
    const gl = this.gl;
    const places = [gl.COLOR_ATTACHMENT0, gl.COLOR_ATTACHMENT1];
    if (!this.pickTarget) {
      this.pickTarget = gl.createFramebuffer();
      this.pickDepth = gl.createRenderbuffer();
      gl.bindFramebuffer(gl.FRAMEBUFFER, this.pickTarget);
      this.pickTextures = places.map((place) => {
        const texture = gl.createTexture()!;
        gl.bindTexture(gl.TEXTURE_2D, texture);
        gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA8, 1, 1);
        gl.framebufferTexture2D(gl.FRAMEBUFFER, place, gl.TEXTURE_2D, texture, 0);
        return texture;
      });
      gl.bindRenderbuffer(gl.RENDERBUFFER, this.pickDepth);
      gl.renderbufferStorage(gl.RENDERBUFFER, gl.DEPTH_COMPONENT24, 1, 1);
      gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, this.pickDepth);
      gl.drawBuffers(places);
    }
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.pickTarget);
    gl.disable(gl.SCISSOR_TEST);
    // A viewport moved so that the one pixel of the target is the one asked for.
    gl.viewport(-Math.floor(x), -Math.floor(this.cssHeight - 1 - y), Math.round(this.cssWidth), Math.round(this.cssHeight));
    gl.depthMask(true);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    const [px, py] = [Math.floor(x) - this.cssWidth / 2, this.cssHeight / 2 - Math.floor(y)];
    const { uFirst } = this.startPass('probe');
    const isNear = this.near(px + 0.5, py - 0.5);
    const isVisible = this.visible(FULL_DETAIL.face, [px - 1, py - 2, px + 2, py + 1]);
    for (const batch of this.batches) {
      if (!isVisible(batch)) continue;
      const version = this.versionOf(batch, 0, 1); // off by a pixel at most
      if (!version) continue;
      gl.bindVertexArray(version[2].array);
      for (let slot = batch.first; slot < batch.first + batch.count; slot++) {
        if (!isNear(slot, batch.mesh)) continue;
        gl.uniform1i(uFirst, slot);
        gl.drawElementsInstanced(gl.TRIANGLES, version[1], gl.UNSIGNED_INT, version[0] * 4, 1);
      }
    }
    gl.bindVertexArray(null);
    return true;
  }

  /** Reads what is at a point of the view. */
  private probe(x: number, y: number): Found | null {
    if (!this.drawProbe(x, y)) return null;
    const gl = this.gl;
    const [instance, depth] = [gl.COLOR_ATTACHMENT0, gl.COLOR_ATTACHMENT1].map((place) => {
      const pixel = new Uint8Array(4);
      gl.readBuffer(place);
      gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
      return pixel[0] + pixel[1] * 256 + pixel[2] * 65536 + pixel[3] * 16777216;
    });
    if (instance === 0) return null;
    const { right, up, back } = this.basis();
    const { scale, target } = this.camera;
    const [across, above] = [(x - this.cssWidth / 2) / scale, (this.cssHeight / 2 - y) / scale];
    const behind = (1 - (2 * depth) / 16777214) * this.radius() * 4 - dot(target, back);
    const slot = instance - 1;
    const at = slot * INSTANCE_TEXELS * 4;
    return {
      node: this.nodeOf[slot],
      mesh: this.batches.find(({ first, count }) => slot >= first && slot < first + count)!.mesh,
      matrix: this.places.slice(at, at + MATRIX_SIZE),
      at: target.map((v, k) => v + right[k] * across + up[k] * above + back[k] * behind) as Vec3,
    };
  }

  // ── Input ────────────────────────────────────────────────────────────────

  private localPoint(event: { clientX: number; clientY: number }) {
    const rect = this.canvas.getBoundingClientRect();
    return { x: event.clientX - rect.left, y: event.clientY - rect.top };
  }

  private bindInput() {
    const { signal } = this.listening;
    const canvas = this.canvas;
    this.surface.canvas.addEventListener('webglcontextlost', this.onContextLost, { signal });
    this.surface.canvas.addEventListener('webglcontextrestored', this.onContextRestored, { signal });
    canvas.addEventListener('wheel', this.onWheel, { passive: false, signal });
    canvas.addEventListener('pointerdown', this.onPointerDown, { signal });
    canvas.addEventListener('pointermove', this.onPointerMove, { signal });
    canvas.addEventListener('pointerup', this.onPointerUp, { signal });
    canvas.addEventListener('pointercancel', this.onPointerUp, { signal });
    canvas.addEventListener('dblclick', () => this.showAll(), { signal });
    canvas.addEventListener('contextmenu', (event) => event.preventDefault(), { signal });
  }

  private onWheel = (event: WheelEvent) => {
    event.preventDefault();
    const { x, y } = this.localPoint(event);
    const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? this.cssHeight : 1;
    const delta = Math.max(-300, Math.min(300, event.deltaY * unit));
    this.zoomBy(Math.exp(-delta * 0.0022), x, y);
  };

  private onPointerDown = (event: PointerEvent) => {
    if (event.button === 1) event.preventDefault();
    this.canvas.setPointerCapture(event.pointerId);
    const point = this.localPoint(event);
    this.pointers.set(event.pointerId, point);
    this.pressed = this.pointers.size === 1 && event.button === 0 ? { ...point, found: this.probe(point.x, point.y) } : null;
    this.canvas.classList.add('uv-dragging');
  };

  private pinch() {
    const [a, b] = [...this.pointers.values()];
    return { distance: Math.hypot(a.x - b.x, a.y - b.y), x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 };
  }

  /** One finger or the left button turns; two fingers, the other buttons or Shift move. */
  private onPointerMove = (event: PointerEvent) => {
    const previous = this.pointers.get(event.pointerId);
    if (!previous) return;
    const point = this.localPoint(event);
    if (this.pressed) {
      if (Math.hypot(point.x - this.pressed.x, point.y - this.pressed.y) < CLICK_DISTANCE) return;
      if (event.buttons === 1 && !event.shiftKey) this.startTurn(this.pressed.found);
      this.pressed = null;
    }
    if (this.pointers.size === 2) {
      this.endTurn();
      const before = this.pinch();
      this.pointers.set(event.pointerId, point);
      const after = this.pinch();
      if (before.distance > 0 && after.distance > 0) this.zoomBy(after.distance / before.distance, after.x, after.y);
      this.panBy(after.x - before.x, after.y - before.y);
      return;
    }
    this.pointers.set(event.pointerId, point);
    const [dx, dy] = [point.x - previous.x, point.y - previous.y];
    if (event.shiftKey || event.buttons & 6) this.panBy(dx, dy);
    else this.turnBy(dx, dy);
  };

  private onPointerUp = (event: PointerEvent) => {
    this.pointers.delete(event.pointerId);
    this.endTurn();
    if (this.pointers.size === 0) this.canvas.classList.remove('uv-dragging');
    if (this.pressed && event.type === 'pointerup') {
      if (this.clicks) this.clicks({ x: this.pressed.x, y: this.pressed.y });
      else this.events.onPick?.(this.pressed.found?.node ?? null);
    }
    this.pressed = null;
  };

  private onContextLost = (event: Event) => {
    event.preventDefault();
    this.contextLost = true;
    this.forgetBuffers();
  };

  private onContextRestored = () => {
    this.contextLost = false;
    if (!this.main) this.surface.programs = createPrograms(this.gl);
    this.upload();
    this.renderNow();
    if (this.isWhole) this.finishScene();
  };

  destroy(): void {
    this.destroyed = true;
    if (this.frame) cancelAnimationFrame(this.frame);
    cancelAnimationFrame(this.paceFrame);
    clearTimeout(this.zoomTimer);
    clearTimeout(this.warmTimer);
    clearTimeout(this.markTimer);
    this.stopGlide();
    this.resizeObserver.disconnect();
    this.releaseBuffers();
    this.listening.abort();
    this.canvas.classList.remove('uv-dragging');
    this.canvas.remove();
    if (!this.main) returnSurface(this.surface);
  }
}
