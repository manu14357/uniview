import { createProgram, parseColor, uniforms, type Uniforms } from '../../../utils/webgl';
import { cameraBasis, fitModelScale, STANDARD_VIEWS, type Camera, type StandardView, type Vec3 } from './camera';
import { LINK_SIZE, MATRIX_SIZE, VERTEX_STRIDE, type ModelBlock, type ModelScene } from './protocol';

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

const PLACE = `#version 300 es
precision highp float;
precision highp int;
layout(location=0) in vec3 aPosition;
uniform sampler2D uInstances;
uniform highp usampler2D uStates;
uniform int uFirst;
uniform mat3 uAxes;
uniform vec3 uTarget;
uniform vec3 uScale;
int instance;
uint state;
mat3 turn;
vec4 own;
vec4 place() {
  instance = uFirst + gl_InstanceID;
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

const FACE_VS = `${PLACE}
layout(location=1) in vec4 aNormal;
layout(location=2) in vec4 aColor;
uniform vec3 uPart;
uniform vec3 uAccent;
uniform float uPixel;
out vec3 vNormal;
out vec4 vColor;
void main() {
  gl_Position = place();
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

const FACE_FS = `#version 300 es
precision highp float;
in vec3 vNormal;
in vec4 vColor;
uniform int uPass;
out vec4 outColor;
void main() {
  bool solid = vColor.a > 0.99;
  if (solid != (uPass == 0)) discard;
  vec3 n = normalize(vNormal);
  if (n.z < 0.0) n = -n;
  float key = max(dot(n, normalize(vec3(-0.35, 0.55, 0.76))), 0.0);
  float fill = max(dot(n, normalize(vec3(0.7, -0.2, 0.68))), 0.0);
  float shine = pow(max(dot(n, normalize(vec3(-0.18, 0.28, 0.94))), 0.0), 48.0);
  vec3 lit = vColor.rgb * (0.34 + 0.56 * key + 0.2 * fill) + vec3(0.1 * shine);
  outColor = vec4(lit, solid ? 1.0 : vColor.a);
}`;

const EDGE_VS = `${PLACE}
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

const PICK_VS = `${PLACE}
flat out uint vInstance;
void main() {
  gl_Position = place();
  vInstance = uint(instance) + 1u;
}`;

const PICK_FS = `#version 300 es
precision highp float;
precision highp int;
flat in uint vInstance;
out vec4 outColor;
void main() {
  outColor = vec4(vInstance & 255u, (vInstance >> 8) & 255u, (vInstance >> 16) & 255u, vInstance >> 24) / 255.0;
}`;

const PLACE_UNIFORMS = ['uInstances', 'uStates', 'uFirst', 'uAxes', 'uTarget', 'uScale'];

interface Programs {
  face: WebGLProgram;
  faceU: Uniforms;
  edge: WebGLProgram;
  edgeU: Uniforms;
  pick: WebGLProgram;
  pickU: Uniforms;
}

interface Surface {
  canvas: HTMLCanvasElement;
  gl: WebGL2RenderingContext;
  programs: Programs;
}

function createPrograms(gl: WebGL2RenderingContext): Programs {
  const face = createProgram(gl, FACE_VS, FACE_FS);
  const edge = createProgram(gl, EDGE_VS, EDGE_FS);
  const pick = createProgram(gl, PICK_VS, PICK_FS);
  gl.enable(gl.DEPTH_TEST);
  gl.depthFunc(gl.LEQUAL);
  gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
  return {
    face,
    faceU: uniforms(gl, face, [...PLACE_UNIFORMS, 'uPart', 'uAccent', 'uPixel', 'uPass']),
    edge,
    edgeU: uniforms(gl, edge, [...PLACE_UNIFORMS, 'uEdge', 'uAccent']),
    pick,
    pickU: uniforms(gl, pick, PLACE_UNIFORMS),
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

/** Placed meshes sorted by mesh, so that each mesh is drawn once for all. */
interface Batch {
  mesh: number;
  first: number;
  count: number;
  /** Diagonal of the largest one. */
  size: number;
  /** The box around all of them, in the scene. */
  center: Vec3;
  half: Vec3;
}

/** A block of geometry on the GPU. */
interface Uploaded {
  faces: WebGLVertexArrayObject;
  lines: WebGLVertexArrayObject;
  buffers: WebGLBuffer[];
}

/** Parts below these sizes in pixels are left out. */
interface Detail {
  face: number;
  edge: number;
}
const FULL_DETAIL: Detail = { face: 0.5, edge: 12 };
/** While a large model moves, so that it follows the pointer. */
const MOVING_DETAIL: Detail = { face: 8, edge: 80 };
/** Placed triangles that every GPU draws in time, whatever their size. */
const LARGE_MODEL = 4e6;
/** A model that has not moved for so long is drawn in full again. */
const STILL_MS = 140;
/** While a model moves, slower frames than this leave out more, and faster ones less. */
const SLOW_FRAME_MS = 28;
const FAST_FRAME_MS = 20;
const MOST_COARSE = 6;

/**
 * WebGL2 view of a 3D model: shaded faces, edge lines, part visibility and
 * selection. Draws only when something changed.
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
  private readonly uploaded = new Map<ModelBlock, Uploaded>();
  private isLarge = false;
  private moving: ReturnType<typeof setTimeout> | undefined;
  /** How many times larger a part has to be to be drawn while the model moves. */
  private coarse = 1;
  private lastMove = 0;
  /** The user has chosen what to look at. */
  private isCameraOwn = false;
  private instanceTexture: WebGLTexture | null = null;
  private stateTexture: WebGLTexture | null = null;
  private pickTarget: WebGLFramebuffer | null = null;
  private pickTexture: WebGLTexture | null = null;
  private pickDepth: WebGLRenderbuffer | null = null;
  private colors!: { background: Vec3; part: Vec3; edge: Vec3; accent: Vec3 };
  private showEdges = true;
  private camera: Camera = { yaw: 0, pitch: 0, target: [0, 0, 0], scale: 1 };
  private fitScale = 1;
  private cssWidth = 1;
  private cssHeight = 1;
  private dpr = 1;
  private frame = 0;
  private contextLost = false;
  private destroyed = false;
  private readonly pointers = new Map<number, { x: number; y: number }>();
  private pressed: { x: number; y: number } | null = null;

  constructor(
    container: HTMLElement,
    palette: ModelPalette,
    private readonly events: { onZoom?: (zoom: number) => void; onPick?: (node: number | null) => void } = {},
  ) {
    this.surface = takeSurface();
    this.canvas = this.surface.canvas;
    this.gl = this.surface.gl;
    container.appendChild(this.canvas);
    this.setPalette(palette);
    this.bindInput();
    this.resizeObserver = new ResizeObserver(() => this.resize());
    this.resizeObserver.observe(container);
    this.resize();
    this.sizeCanvas(); // takes the GPU a moment, while the worker still reads
  }

  // ── Scene ────────────────────────────────────────────────────────────────

  setScene(scene: ModelScene): void {
    this.scene = scene;
    this.upload();
    this.setView('Isometric');
    this.renderNow();
  }

  /** The same scene with more parts in it. What the user looks at stays in place. */
  growScene(scene: ModelScene): void {
    const centerOf = (b: number[]) => [(b[0] + b[3]) / 2, (b[1] + b[4]) / 2, (b[2] + b[5]) / 2];
    const before = centerOf(this.scene?.info.bounds ?? scene.info.bounds);
    const after = centerOf(scene.info.bounds);
    this.scene = scene;
    this.upload();
    if (this.isCameraOwn) {
      this.camera.target = this.camera.target.map((v, k) => v + before[k] - after[k]) as Vec3;
      this.fitScale = fitModelScale(this.half(), this.basis(), this.cssWidth, this.cssHeight);
      this.changed();
    } else this.fit();
  }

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
    this.uploadStates();
    this.requestRender();
  }

  private releaseInstances() {
    const gl = this.gl;
    gl.deleteTexture(this.instanceTexture);
    gl.deleteTexture(this.stateTexture);
    this.instanceTexture = this.stateTexture = null;
  }

  private releaseBlock(block: ModelBlock) {
    const { faces, lines, buffers } = this.uploaded.get(block)!;
    this.gl.deleteVertexArray(faces);
    this.gl.deleteVertexArray(lines);
    for (const buffer of buffers) this.gl.deleteBuffer(buffer);
    this.uploaded.delete(block);
  }

  private releaseBuffers() {
    const gl = this.gl;
    for (const block of [...this.uploaded.keys()]) this.releaseBlock(block);
    this.releaseInstances();
    gl.deleteFramebuffer(this.pickTarget);
    gl.deleteTexture(this.pickTexture);
    gl.deleteRenderbuffer(this.pickDepth);
    this.forgetBuffers();
  }

  private forgetBuffers() {
    this.uploaded.clear();
    this.instanceTexture = this.stateTexture = this.pickTexture = null;
    this.pickTarget = null;
    this.pickDepth = null;
  }

  private buffer(target: number, data: AllowSharedBufferSource): WebGLBuffer {
    const buffer = this.gl.createBuffer()!;
    this.gl.bindBuffer(target, buffer);
    this.gl.bufferData(target, data, this.gl.STATIC_DRAW);
    return buffer;
  }

  private uploadBlock({ vertices, indices, edges }: ModelBlock): Uploaded {
    const gl = this.gl;
    const faces = gl.createVertexArray()!;
    gl.bindVertexArray(faces);
    const buffers = [this.buffer(gl.ARRAY_BUFFER, vertices)];
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 3, gl.FLOAT, false, VERTEX_STRIDE, 0);
    gl.enableVertexAttribArray(1);
    gl.vertexAttribPointer(1, 4, gl.BYTE, true, VERTEX_STRIDE, 12);
    gl.enableVertexAttribArray(2);
    gl.vertexAttribPointer(2, 4, gl.UNSIGNED_BYTE, true, VERTEX_STRIDE, 16);
    buffers.push(this.buffer(gl.ELEMENT_ARRAY_BUFFER, indices));
    const lines = gl.createVertexArray()!;
    gl.bindVertexArray(lines);
    buffers.push(this.buffer(gl.ARRAY_BUFFER, edges));
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 12, 0);
    gl.bindVertexArray(null);
    return { faces, lines, buffers };
  }

  private upload() {
    const scene = this.scene;
    const blocks = new Set(scene?.blocks);
    for (const block of [...this.uploaded.keys()]) if (!blocks.has(block)) this.releaseBlock(block);
    this.releaseInstances();
    if (!scene) return;
    for (const block of blocks) if (!this.uploaded.has(block)) this.uploaded.set(block, this.uploadBlock(block));
    this.uploadInstances(scene);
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

  private uploadInstances({ matrices, links, info }: ModelScene) {
    const count = links.length / LINK_SIZE;
    // A counting sort by mesh.
    const starts = new Uint32Array(info.meshes.length + 1);
    for (let i = 0; i < count; i++) starts[links[i * LINK_SIZE] + 1]++;
    for (let m = 0; m < info.meshes.length; m++) starts[m + 1] += starts[m];
    const low = new Float32Array(info.meshes.length * 3).fill(Infinity);
    const high = new Float32Array(info.meshes.length * 3).fill(-Infinity);
    const sizes = new Float32Array(info.meshes.length);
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
      sizes[mesh] = Math.max(sizes[mesh], Math.sqrt(size));
    }
    this.batches = info.meshes
      .map((_, mesh) => {
        const ends = [0, 1, 2].map((k) => [low[mesh * 3 + k], high[mesh * 3 + k]]);
        return {
          mesh,
          first: starts[mesh],
          count: starts[mesh + 1] - starts[mesh],
          size: sizes[mesh],
          center: ends.map(([a, b]) => (a + b) / 2) as Vec3,
          half: ends.map(([a, b]) => (b - a) / 2) as Vec3,
        };
      })
      .filter((batch) => batch.count > 0);
    this.isLarge = this.batches.reduce((sum, { mesh, count }) => sum + (info.meshes[mesh][1] / 3) * count, 0) > LARGE_MODEL;

    const rows = (texels: number) => Math.max(1, Math.ceil(texels / TEXTURE_WIDTH));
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
    }
    if (keep) this.states.set(previous.subarray(0, count));
    const gl = this.gl;
    this.instanceTexture = this.texture(gl.RGBA32F, gl.RGBA, gl.FLOAT, count * INSTANCE_TEXELS, data);
    this.stateTexture = this.texture(gl.R8UI, gl.RED_INTEGER, gl.UNSIGNED_BYTE, count, this.states);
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

  private basis() {
    return cameraBasis(this.camera.yaw, this.camera.pitch, this.scene?.info.yUp ?? false);
  }

  get zoom(): number {
    return this.camera.scale / this.fitScale;
  }

  setView(view: StandardView): void {
    [this.camera.yaw, this.camera.pitch] = STANDARD_VIEWS[view];
    this.fit();
  }

  fit(): void {
    this.fitScale = fitModelScale(this.half(), this.basis(), this.cssWidth, this.cssHeight);
    this.camera.scale = this.fitScale;
    this.camera.target = [0, 0, 0];
    this.isCameraOwn = false;
    this.changed();
  }

  zoomBy(factor: number, px = this.cssWidth / 2, py = this.cssHeight / 2): void {
    const scale = Math.min(Math.max(this.camera.scale * factor, this.fitScale * MIN_ZOOM), this.fitScale * MAX_ZOOM);
    // The point under the pointer stays where it is.
    const shift = 1 / this.camera.scale - 1 / scale;
    this.moveTarget((px - this.cssWidth / 2) * shift, (this.cssHeight / 2 - py) * shift);
    this.camera.scale = scale;
    this.moved();
  }

  panBy(dx: number, dy: number): void {
    this.moveTarget(-dx / this.camera.scale, dy / this.camera.scale);
    this.moved();
  }

  turnBy(dx: number, dy: number): void {
    const limit = Math.PI / 2;
    this.camera.yaw -= dx * TURN_SPEED;
    this.camera.pitch = Math.min(Math.max(this.camera.pitch + dy * TURN_SPEED, -limit), limit);
    this.moved();
  }

  private moveTarget(right: number, up: number) {
    const basis = this.basis();
    this.camera.target = this.camera.target.map((v, k) => v + basis.right[k] * right + basis.up[k] * up) as Vec3;
  }

  /** The user moves the model. */
  private moved() {
    this.isCameraOwn = true;
    if (this.isLarge) {
      clearTimeout(this.moving);
      this.moving = setTimeout(() => {
        this.moving = undefined;
        this.requestRender();
      }, STILL_MS);
    }
    this.changed();
  }

  private changed() {
    this.events.onZoom?.(this.zoom);
    this.requestRender();
  }

  // ── Rendering ────────────────────────────────────────────────────────────

  private resize() {
    const rect = this.canvas.parentElement?.getBoundingClientRect();
    if (!rect) return;
    const zoom = this.zoom;
    this.cssWidth = Math.max(1, rect.width);
    this.cssHeight = Math.max(1, rect.height);
    this.dpr = Math.min(window.devicePixelRatio || 1, 2);
    if (this.scene) {
      this.sizeCanvas();
      this.fitScale = fitModelScale(this.half(), this.basis(), this.cssWidth, this.cssHeight);
      this.camera.scale = this.fitScale * zoom;
      this.events.onZoom?.(zoom);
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

  requestRender(): void {
    if (this.frame || this.destroyed) return;
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      this.renderNow();
    });
  }

  private use(program: WebGLProgram, u: Uniforms) {
    const gl = this.gl;
    const { right, up, back } = this.basis();
    const { scale, target } = this.camera;
    const radius = Math.max(Math.hypot(...this.half()), 1e-6);
    gl.useProgram(program);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this.instanceTexture);
    gl.activeTexture(gl.TEXTURE1);
    gl.bindTexture(gl.TEXTURE_2D, this.stateTexture);
    gl.activeTexture(gl.TEXTURE0);
    gl.uniform1i(u.uInstances, 0);
    gl.uniform1i(u.uStates, 1);
    gl.uniformMatrix3fv(u.uAxes, false, [...right, ...up, ...back]);
    gl.uniform3fv(u.uTarget, target);
    // Parts the file hides can lie outside the model's bounds: leave room.
    gl.uniform3f(u.uScale, (2 * scale) / this.cssWidth, (2 * scale) / this.cssHeight, 1 / (radius * 4));
  }

  /**
   * The batches that can be seen: of at least `least` pixels and, at least in
   * part, inside a box of the view. That is given in CSS pixels around its centre.
   */
  private *visible(least: number, [x0, y0, x1, y1]: readonly number[]): Generator<Batch> {
    const { right, up } = this.basis();
    const { scale, target } = this.camera;
    const smallest = least / (scale * this.dpr);
    const isOutside = ({ center, half }: Batch, axis: Vec3, from: number, to: number) => {
      const at = (center[0] - target[0]) * axis[0] + (center[1] - target[1]) * axis[1] + (center[2] - target[2]) * axis[2];
      const reach = half[0] * Math.abs(axis[0]) + half[1] * Math.abs(axis[1]) + half[2] * Math.abs(axis[2]);
      return (at + reach) * scale < from - 1 || (at - reach) * scale > to + 1;
    };
    for (const batch of this.batches) {
      if (batch.size < smallest || isOutside(batch, right, x0, x1) || isOutside(batch, up, y0, y1)) continue;
      yield batch;
    }
  }

  private wholeView(): number[] {
    return [-this.cssWidth / 2, -this.cssHeight / 2, this.cssWidth / 2, this.cssHeight / 2];
  }

  private drawFaces(u: Uniforms, least: number, view = this.wholeView()) {
    const gl = this.gl;
    const { blocks, info } = this.scene!;
    let bound = -1;
    for (const { mesh, first, count } of this.visible(least, view)) {
      const [start, size, , , , , , block] = info.meshes[mesh];
      if (!size) continue;
      if (block !== bound) gl.bindVertexArray(this.uploaded.get(blocks[block])!.faces);
      bound = block;
      gl.uniform1i(u.uFirst, first);
      gl.drawElementsInstanced(gl.TRIANGLES, size, gl.UNSIGNED_INT, start * 4, count);
    }
  }

  private drawEdges(u: Uniforms, least: number) {
    const gl = this.gl;
    const { blocks, info } = this.scene!;
    let bound = -1;
    for (const { mesh, first, count } of this.visible(least, this.wholeView())) {
      const [, , start, size, , , , block] = info.meshes[mesh];
      if (!size) continue;
      if (block !== bound) gl.bindVertexArray(this.uploaded.get(blocks[block])!.lines);
      bound = block;
      gl.uniform1i(u.uFirst, first);
      gl.drawArraysInstanced(gl.LINES, start, size, count);
    }
  }

  private detail(): Detail {
    if (this.moving === undefined) return FULL_DETAIL;
    const now = performance.now();
    const frame = now - this.lastMove;
    this.lastMove = now;
    // Longer than that, and the user paused.
    if (frame > SLOW_FRAME_MS && frame < STILL_MS) this.coarse = Math.min(this.coarse * 1.5, MOST_COARSE);
    else if (frame < FAST_FRAME_MS) this.coarse = Math.max(this.coarse / 1.05, 1);
    return { face: MOVING_DETAIL.face * this.coarse, edge: MOVING_DETAIL.edge * this.coarse };
  }

  renderNow(): void {
    if (this.contextLost || this.destroyed) return;
    const gl = this.gl;
    const { face, faceU, edge, edgeU } = this.surface.programs;
    const { background, part, accent, edge: edgeColor } = this.colors;
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    const height = Math.round(this.cssHeight * this.dpr);
    gl.viewport(0, this.canvas.height - height, Math.round(this.cssWidth * this.dpr), height);
    gl.clearColor(...background, 1);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    if (!this.scene || !this.instanceTexture) return;
    const detail = this.detail();

    this.use(face, faceU);
    gl.uniform3fv(faceU.uPart, part);
    gl.uniform1f(faceU.uPixel, 1 / this.camera.scale);
    gl.uniform3fv(faceU.uAccent, accent);
    gl.uniform1i(faceU.uPass, 0);
    this.drawFaces(faceU, detail.face);
    if (this.showEdges) {
      this.use(edge, edgeU);
      gl.uniform3fv(edgeU.uEdge, edgeColor);
      gl.uniform3fv(edgeU.uAccent, accent);
      this.drawEdges(edgeU, detail.edge);
    }
    if (this.scene.info.transparent) {
      this.use(face, faceU);
      gl.uniform1i(faceU.uPass, 1);
      gl.enable(gl.BLEND);
      gl.depthMask(false);
      this.drawFaces(faceU, detail.face);
      gl.depthMask(true);
      gl.disable(gl.BLEND);
    }
    gl.bindVertexArray(null);
  }

  /** The node whose part is at this point of the canvas, in CSS pixels. */
  private pick(x: number, y: number): number | null {
    if (!this.scene || !this.instanceTexture || this.contextLost) return null;
    const gl = this.gl;
    if (!this.pickTarget) {
      this.pickTarget = gl.createFramebuffer();
      this.pickTexture = this.gl.createTexture();
      this.pickDepth = gl.createRenderbuffer();
      gl.bindTexture(gl.TEXTURE_2D, this.pickTexture);
      gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA8, 1, 1);
      gl.bindRenderbuffer(gl.RENDERBUFFER, this.pickDepth);
      gl.renderbufferStorage(gl.RENDERBUFFER, gl.DEPTH_COMPONENT24, 1, 1);
      gl.bindFramebuffer(gl.FRAMEBUFFER, this.pickTarget);
      gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, this.pickTexture, 0);
      gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, this.pickDepth);
    }
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.pickTarget);
    // A viewport moved so that the one pixel of the target is the one asked for.
    gl.viewport(-Math.floor(x), -Math.floor(this.cssHeight - 1 - y), Math.round(this.cssWidth), Math.round(this.cssHeight));
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    const { pick, pickU } = this.surface.programs;
    this.use(pick, pickU);
    const [px, py] = [Math.floor(x) - this.cssWidth / 2, this.cssHeight / 2 - Math.floor(y)];
    this.drawFaces(pickU, FULL_DETAIL.face, [px - 1, py - 2, px + 2, py + 1]);
    gl.bindVertexArray(null);
    const pixel = new Uint8Array(4);
    gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    const instance = pixel[0] + pixel[1] * 256 + pixel[2] * 65536 + pixel[3] * 16777216 - 1;
    return instance >= 0 ? this.nodeOf[instance] : null;
  }

  // ── Input ────────────────────────────────────────────────────────────────

  private localPoint(event: { clientX: number; clientY: number }) {
    const rect = this.canvas.getBoundingClientRect();
    return { x: event.clientX - rect.left, y: event.clientY - rect.top };
  }

  private bindInput() {
    const { signal } = this.listening;
    const canvas = this.canvas;
    canvas.addEventListener('webglcontextlost', this.onContextLost, { signal });
    canvas.addEventListener('webglcontextrestored', this.onContextRestored, { signal });
    canvas.addEventListener('wheel', this.onWheel, { passive: false, signal });
    canvas.addEventListener('pointerdown', this.onPointerDown, { signal });
    canvas.addEventListener('pointermove', this.onPointerMove, { signal });
    canvas.addEventListener('pointerup', this.onPointerUp, { signal });
    canvas.addEventListener('pointercancel', this.onPointerUp, { signal });
    canvas.addEventListener('dblclick', () => this.fit(), { signal });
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
    this.pressed = this.pointers.size === 1 && event.button === 0 ? point : null;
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
      this.pressed = null;
    }
    if (this.pointers.size === 2) {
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
    if (this.pointers.size === 0) this.canvas.classList.remove('uv-dragging');
    if (this.pressed && event.type === 'pointerup') this.events.onPick?.(this.pick(this.pressed.x, this.pressed.y));
    this.pressed = null;
  };

  private onContextLost = (event: Event) => {
    event.preventDefault();
    this.contextLost = true;
    this.forgetBuffers();
  };

  private onContextRestored = () => {
    this.contextLost = false;
    this.surface.programs = createPrograms(this.gl);
    this.upload();
    this.renderNow();
  };

  destroy(): void {
    this.destroyed = true;
    if (this.frame) cancelAnimationFrame(this.frame);
    clearTimeout(this.moving);
    this.resizeObserver.disconnect();
    this.releaseBuffers();
    this.listening.abort();
    this.canvas.classList.remove('uv-dragging');
    this.canvas.remove();
    returnSurface(this.surface);
  }
}
