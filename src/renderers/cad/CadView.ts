import { createProgram, parseColor, uniforms, type Uniforms } from '../../utils/webgl';
import { drawLabels, type LabelView } from './labels';
import { pictureTexture } from './pictures';
import { PATTERN_ROW, PATTERNS_PER_ROW, SEGMENT_STRIDE, VERTEX_STRIDE, type CadPicture, type CadScene } from './protocol';

export interface CadPalette {
  /** Canvas colour around the drawing (and the model-space background). */
  background: string;
  /** Sheet colour for layout tabs. */
  paper: string;
  /** Colour of ACI 7 ("white/black") entities. */
  ink: string;
}

export interface ViewState {
  /** CSS pixels per drawing unit. */
  scale: number;
  /** Scale that fits the drawing; zoom percentages are relative to it. */
  fitScale: number;
  centerX: number;
  centerY: number;
}

type Listener<T> = (value: T) => void;

/** Dots in CSS pixels. Dimensions leave one at each point they measure, so they stay as small as in CAD. */
const POINT_SIZE = 1.5;

/** Colour of linework: what hardly differs from the background is moved towards the ink. */
const CONTRAST = `
vec3 contrastColor(vec3 c, float flags) {
  if (mod(flags, 2.0) >= 1.0) return uInk;
  float lc = dot(c, vec3(0.299, 0.587, 0.114));
  float ls = dot(uSurface, vec3(0.299, 0.587, 0.114));
  return abs(lc - ls) < 0.18 ? mix(c, uInk, 0.65) : c;
}`;

const SEGMENT_VS = `#version 300 es
precision highp float;
layout(location=0) in vec4 aEnds;
layout(location=1) in vec2 aDash;
layout(location=2) in vec4 aColor;
layout(location=3) in vec2 aLayerPattern;
layout(location=4) in vec2 aFlagsWeight;
layout(location=5) in float aBend;
uniform vec2 uCenter;
uniform float uScale;
uniform vec2 uViewport;
uniform float uDpr;
uniform float uLineweightScale;
uniform sampler2D uLayers;
uniform vec3 uInk;
uniform vec3 uSurface;
out vec4 vColor;
out float vDash;
out vec2 vAt;
flat out float vLength;
flat out float vHalf;
flat out vec2 vCurve;
flat out int vPattern;
${CONTRAST}
void main() {
  int layer = int(aLayerPattern.x);
  if (texelFetch(uLayers, ivec2(layer % 256, layer / 256), 0).r < 0.5) {
    gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
    return;
  }
  int corner = gl_VertexID;
  float t = float(corner & 1);
  float side = (corner & 2) == 0 ? -1.0 : 1.0;
  vec2 a = (aEnds.xy - uCenter) * uScale * uDpr;
  vec2 b = (aEnds.zw - uCenter) * uScale * uDpr;
  vec2 d = b - a;
  float len = length(d);
  vec2 dir = len > 1e-4 ? d / len : vec2(1.0, 0.0);
  vec2 normal = vec2(-dir.y, dir.x);
  float widthCss = 1.0;
  if (aFlagsWeight.y > 0.0 && uLineweightScale > 0.0) {
    widthCss = max(1.0, aFlagsWeight.y * 0.01 * uLineweightScale);
  }
  float halfWidth = 0.5 * widthCss * uDpr;
  float reach = halfWidth + 1.0;
  float past = (t * 2.0 - 1.0) * reach;
  // A chord of a curve: how far the curve turns over it, left positive.
  float bend = aBend * 0.5;
  float rise = -0.5 * len * tan(bend * 0.25);
  vCurve = vec2(0.0);
  float beside = side * reach;
  if (abs(rise) > 0.02) {
    // Centre of the arc beside the middle of the chord, and its radius.
    vCurve = vec2(0.5 * len / tan(bend * 0.5), abs(0.5 * len / sin(bend * 0.5)));
    if (side * rise > 0.0) beside += rise;
  }
  vec2 p = mix(a, b, t) + dir * past + normal * beside;
  gl_Position = vec4(p / (uViewport * uDpr) * 2.0, 0.0, 1.0);
  float param = len > 1e-4 ? t + past / len : t;
  vDash = mix(aDash.x, aDash.y, param);
  // Pixels along the segment from its start, and to its side.
  vAt = vec2(t * len + past, beside);
  vLength = len;
  vHalf = halfWidth;
  vPattern = int(aLayerPattern.y);
  vColor = vec4(contrastColor(aColor.rgb, aFlagsWeight.x), aColor.a);
}`;

const SEGMENT_FS = `#version 300 es
precision highp float;
in vec4 vColor;
in float vDash;
in vec2 vAt;
flat in float vLength;
flat in float vHalf;
flat in vec2 vCurve;
flat in int vPattern;
uniform highp sampler2D uPatterns;
out vec4 outColor;
void main() {
  // Distance to the segment: round ends, so the chords of a curve join smoothly
  // and a line stops where it ends.
  float away = length(vec2(vAt.x - clamp(vAt.x, 0.0, vLength), vAt.y));
  if (vCurve.y > 0.0 && vAt.x > 0.0 && vAt.x < vLength) {
    // Distance to the circle, without taking the difference of two long ones.
    float centre = length(vec2(vAt.x - 0.5 * vLength, vAt.y - vCurve.x));
    away = abs(vAt.x * (vAt.x - vLength) + vAt.y * (vAt.y - 2.0 * vCurve.x)) / (centre + vCurve.y);
  }
  float coverage = clamp(vHalf + 0.5 - away, 0.0, 1.0);
  if (coverage <= 0.0) discard;
  if (vPattern > 0) {
    int index = vPattern - 1;
    ivec2 base = ivec2((index % ${PATTERNS_PER_ROW}) * ${PATTERN_ROW}, index / ${PATTERNS_PER_ROW});
    float count = texelFetch(uPatterns, base, 0).r;
    float period = texelFetch(uPatterns, base + ivec2(1, 0), 0).r;
    float pixel = fwidth(vDash);
    // Too dense to resolve on screen: draw continuous, as AutoCAD does.
    if (count > 0.5 && period > pixel * 4.0) {
      float u = mod(vDash, period);
      float acc = 0.0;
      bool on = true;
      for (int i = 0; i < ${PATTERN_ROW - 2}; i++) {
        if (float(i) >= count) break;
        float e = texelFetch(uPatterns, base + ivec2(2 + i, 0), 0).r;
        if (e == 0.0) {
          if (abs(u - acc) <= pixel) { on = true; break; }
          on = false;
          continue;
        }
        float span = abs(e);
        if (u < acc + span) { on = e > 0.0; break; }
        acc += span;
      }
      if (!on) discard;
    }
  }
  outColor = vec4(vColor.rgb, vColor.a * coverage);
}`;

const VERTEX_VS = `#version 300 es
precision highp float;
layout(location=0) in vec2 aPos;
layout(location=1) in vec4 aColor;
layout(location=2) in vec2 aLayerFlags;
uniform vec2 uCenter;
uniform float uScale;
uniform vec2 uViewport;
uniform float uDpr;
uniform float uPointSize;
uniform sampler2D uLayers;
uniform vec3 uInk;
uniform vec3 uSurface;
out vec4 vColor;
${CONTRAST}
void main() {
  int layer = int(aLayerFlags.x);
  if (texelFetch(uLayers, ivec2(layer % 256, layer / 256), 0).r < 0.5) {
    gl_Position = vec4(2.0, 2.0, 2.0, 1.0);
    return;
  }
  vec2 p = (aPos - uCenter) * uScale;
  gl_Position = vec4(p / uViewport * 2.0, 0.0, 1.0);
  gl_PointSize = uPointSize * uDpr;
  float flags = aLayerFlags.y;
  vec3 c = aColor.rgb;
  if (mod(flags, 2.0) >= 1.0) c = uInk;
  if (mod(floor(flags / 2.0), 2.0) >= 1.0) c = uSurface;
  if (mod(floor(flags / 4.0), 2.0) >= 1.0) c = contrastColor(c, flags);
  vColor = vec4(c, aColor.a);
}`;

const VERTEX_FS = `#version 300 es
precision highp float;
in vec4 vColor;
uniform float uRound;
out vec4 outColor;
void main() {
  if (uRound > 0.5 && length(gl_PointCoord - 0.5) > 0.5) discard;
  outColor = vColor;
}`;

const RECT_VS = `#version 300 es
precision highp float;
uniform vec4 uRect;
uniform vec2 uCenter;
uniform float uScale;
uniform vec2 uViewport;
uniform vec2 uOffsetPx;
void main() {
  vec2 corner = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));
  vec2 world = mix(uRect.xy, uRect.zw, corner);
  vec2 p = (world - uCenter) * uScale + uOffsetPx;
  gl_Position = vec4(p / uViewport * 2.0, 0.0, 1.0);
}`;

const RECT_FS = `#version 300 es
precision highp float;
uniform vec4 uColor;
out vec4 outColor;
void main() { outColor = uColor; }`;

const PICTURE_VS = `#version 300 es
precision highp float;
uniform vec4 uRect;
uniform vec2 uCenter;
uniform float uScale;
uniform vec2 uViewport;
out vec2 vAt;
void main() {
  vec2 corner = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));
  vec2 p = (mix(uRect.xy, uRect.zw, corner) - uCenter) * uScale;
  gl_Position = vec4(p / uViewport * 2.0, 0.0, 1.0);
  // The first row of a picture is its upper one.
  vAt = vec2(corner.x, 1.0 - corner.y);
}`;

const PICTURE_FS = `#version 300 es
precision highp float;
in vec2 vAt;
uniform sampler2D uPicture;
out vec4 outColor;
void main() { outColor = texture(uPicture, vAt); }`;

/** Scale that fits `bounds` into a viewport with a margin. */
export function fitScale(
  bounds: readonly [number, number, number, number],
  width: number,
  height: number,
  margin = 0.06,
): number {
  const w = Math.max(bounds[2] - bounds[0], 1e-9);
  const h = Math.max(bounds[3] - bounds[1], 1e-9);
  const usableW = Math.max(width * (1 - 2 * margin), 1);
  const usableH = Math.max(height * (1 - 2 * margin), 1);
  return Math.min(usableW / w, usableH / h);
}

/** The shader programs of a context. */
interface Programs {
  segment: WebGLProgram;
  segU: Uniforms;
  vertex: WebGLProgram;
  vertU: Uniforms;
  rect: WebGLProgram;
  rectU: Uniforms;
  picture: WebGLProgram;
  pictureU: Uniforms;
}

function createPrograms(gl: WebGL2RenderingContext): Programs {
  const segment = createProgram(gl, SEGMENT_VS, SEGMENT_FS);
  const vertex = createProgram(gl, VERTEX_VS, VERTEX_FS);
  const rect = createProgram(gl, RECT_VS, RECT_FS);
  const picture = createProgram(gl, PICTURE_VS, PICTURE_FS);
  gl.enable(gl.BLEND);
  gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
  gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
  return {
    segment,
    segU: uniforms(gl, segment, [
      'uCenter', 'uScale', 'uViewport', 'uDpr', 'uLineweightScale', 'uLayers', 'uPatterns', 'uInk', 'uSurface',
    ]),
    vertex,
    vertU: uniforms(gl, vertex, [
      'uCenter', 'uScale', 'uViewport', 'uDpr', 'uPointSize', 'uLayers', 'uInk', 'uSurface', 'uRound',
    ]),
    rect,
    rectU: uniforms(gl, rect, ['uRect', 'uCenter', 'uScale', 'uViewport', 'uOffsetPx', 'uColor']),
    picture,
    pictureU: uniforms(gl, picture, ['uRect', 'uCenter', 'uScale', 'uViewport', 'uPicture']),
  };
}

/** A canvas with its context and compiled shaders. */
interface GlSurface {
  canvas: HTMLCanvasElement;
  gl: WebGL2RenderingContext;
  programs: Programs;
}

function createSurface(): GlSurface {
  const canvas = document.createElement('canvas');
  canvas.className = 'uv-cad-canvas';
  canvas.setAttribute('aria-hidden', 'true');
  canvas.width = canvas.height = 1; // sized when there is a drawing to show
  const gl = canvas.getContext('webgl2', {
    antialias: true, // for fills: lines smooth their own edges
    alpha: false,
    depth: false,
    stencil: false,
    preserveDrawingBuffer: false,
    powerPreference: 'high-performance',
  });
  if (!gl) throw new Error('WebGL2 is not available in this browser.');
  return { canvas, gl, programs: createPrograms(gl) };
}

/**
 * The surface of the last closed view, for the next one. Making a context and
 * compiling the shaders takes longer than drawing most files.
 */
let spare: GlSurface | null = null;

function takeSurface(): GlSurface {
  const surface = spare;
  spare = null;
  return surface && !surface.gl.isContextLost() ? surface : createSurface();
}

function returnSurface(surface: GlSurface) {
  if (spare || surface.gl.isContextLost()) {
    surface.gl.getExtension('WEBGL_lose_context')?.loseContext();
    return;
  }
  // The smallest drawing buffer: a spare should not hold on to memory.
  surface.canvas.width = surface.canvas.height = 1;
  spare = surface;
}

const MIN_ZOOM = 1 / 50;
const MAX_ZOOM = 20000;

/**
 * WebGL2 renderer for compiled CAD scenes: instanced antialiased segments
 * with lineweights and shader-side linetypes, plus fills, points and the
 * paper sheet of layout tabs. Draws only when something changed.
 */
export class CadView {
  readonly canvas: HTMLCanvasElement;
  /** 2D overlay for text the engine hands over as labels; made when needed. */
  private labelCanvas: HTMLCanvasElement | null = null;
  private readonly gl: WebGL2RenderingContext;
  private readonly surface: GlSurface;
  /** Ends all canvas listeners: the canvas outlives the view. */
  private readonly listening = new AbortController();
  private segmentVao: WebGLVertexArrayObject | null = null;
  private pointVao: WebGLVertexArrayObject | null = null;
  private fillVao: WebGLVertexArrayObject | null = null;
  private buffers: WebGLBuffer[] = [];
  /** The pictures of the sheet, which lie under its lines. */
  private pictures: { box: CadPicture['box']; texture: WebGLTexture }[] = [];
  private layerTexture: WebGLTexture | null = null;
  private patternTexture: WebGLTexture | null = null;
  private scene: CadScene | null = null;
  private layerVisibility = new Uint8Array(256);
  private palette: CadPalette;
  private colors = { background: [1, 1, 1], paper: [1, 1, 1], ink: [0, 0, 0] };
  private lineweights = true;
  private view: ViewState = { scale: 1, fitScale: 1, centerX: 0, centerY: 0 };
  private cssWidth = 1;
  private cssHeight = 1;
  private dpr = 1;
  private frame = 0;
  private contextLost = false;
  private readonly resizeObserver: ResizeObserver;
  private readonly viewListeners = new Set<Listener<ViewState>>();
  private readonly cursorListeners = new Set<Listener<{ x: number; y: number } | null>>();
  private readonly pointers = new Map<number, { x: number; y: number }>();
  private pinchDistance = 0;
  private destroyed = false;

  constructor(container: HTMLElement, palette: CadPalette) {
    this.surface = takeSurface();
    this.canvas = this.surface.canvas;
    this.gl = this.surface.gl;
    container.appendChild(this.canvas);
    this.palette = palette;
    this.setPalette(palette);
    const { signal } = this.listening;
    this.canvas.addEventListener('webglcontextlost', this.onContextLost, { signal });
    this.canvas.addEventListener('webglcontextrestored', this.onContextRestored, { signal });
    this.bindInput();
    this.resizeObserver = new ResizeObserver(() => this.resize());
    this.resizeObserver.observe(container);
    this.resize();
  }

  // ── Scene ────────────────────────────────────────────────────────────────

  setScene(scene: CadScene, layerVisible: (name: string) => boolean): void {
    this.scene = scene;
    this.sizeCanvas();
    this.layerVisibility = new Uint8Array(Math.max(256, Math.ceil(scene.layerNames.length / 256) * 256));
    scene.layerNames.forEach((name, i) => {
      this.layerVisibility[i] = layerVisible(name) ? 255 : 0;
    });
    if (scene.labels.length > 0 && !this.labelCanvas) {
      this.labelCanvas = document.createElement('canvas');
      this.labelCanvas.className = 'uv-cad-labels';
      this.labelCanvas.setAttribute('aria-hidden', 'true');
      this.canvas.after(this.labelCanvas);
      this.sizeLabelCanvas();
    }
    this.upload();
    this.fit();
    // Now rather than in the next frame: the drawing then shows one earlier.
    this.renderNow();
  }

  /** Show or hide every layer whose name matches. */
  setLayerVisible(name: string, visible: boolean): void {
    if (!this.scene) return;
    const key = name.toLowerCase();
    this.scene.layerNames.forEach((layer, i) => {
      if (layer.toLowerCase() === key) this.layerVisibility[i] = visible ? 255 : 0;
    });
    this.uploadLayers();
    this.requestRender();
  }

  setPalette(palette: CadPalette): void {
    this.palette = palette;
    this.colors = {
      background: parseColor(palette.background),
      paper: parseColor(palette.paper),
      ink: parseColor(palette.ink),
    };
    this.requestRender();
  }

  setLineweights(enabled: boolean): void {
    this.lineweights = enabled;
    this.requestRender();
  }

  getPalette(): CadPalette {
    return this.palette;
  }

  getScene(): CadScene | null {
    return this.scene;
  }

  isLayerIndexVisible(index: number): boolean {
    return this.layerVisibility[index] > 0;
  }

  private releaseBuffers() {
    const gl = this.gl;
    for (const buffer of this.buffers) gl.deleteBuffer(buffer);
    this.buffers = [];
    for (const vao of [this.segmentVao, this.pointVao, this.fillVao]) if (vao) gl.deleteVertexArray(vao);
    this.segmentVao = this.pointVao = this.fillVao = null;
    for (const { texture } of this.pictures) gl.deleteTexture(texture);
    this.pictures = [];
  }

  private upload() {
    const gl = this.gl;
    const scene = this.scene;
    if (!scene || this.contextLost) return;
    this.releaseBuffers();

    const makeBuffer = (data: ArrayBuffer) => {
      const buffer = gl.createBuffer()!;
      gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
      gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW);
      this.buffers.push(buffer);
      return buffer;
    };

    if (scene.segmentCount > 0) {
      this.segmentVao = gl.createVertexArray();
      gl.bindVertexArray(this.segmentVao);
      makeBuffer(scene.segments);
      const s = SEGMENT_STRIDE;
      const attr = (loc: number, size: number, type: number, normalized: boolean, offset: number) => {
        gl.enableVertexAttribArray(loc);
        gl.vertexAttribPointer(loc, size, type, normalized, s, offset);
        gl.vertexAttribDivisor(loc, 1);
      };
      attr(0, 4, gl.FLOAT, false, 0);
      attr(1, 2, gl.FLOAT, false, 16);
      attr(2, 4, gl.UNSIGNED_BYTE, true, 24);
      attr(3, 2, gl.UNSIGNED_SHORT, false, 28);
      attr(4, 2, gl.UNSIGNED_BYTE, false, 32);
      attr(5, 1, gl.SHORT, true, 34);
    }

    const vertexVao = (data: ArrayBuffer, count: number) => {
      if (count === 0) return null;
      const vao = gl.createVertexArray();
      gl.bindVertexArray(vao);
      makeBuffer(data);
      const s = VERTEX_STRIDE;
      gl.enableVertexAttribArray(0);
      gl.vertexAttribPointer(0, 2, gl.FLOAT, false, s, 0);
      gl.enableVertexAttribArray(1);
      gl.vertexAttribPointer(1, 4, gl.UNSIGNED_BYTE, true, s, 8);
      // Layer (u16 at 12) and flags (u8 at 14) read as two shorts: the flags
      // byte is the low byte of the second short, padding the high byte.
      gl.enableVertexAttribArray(2);
      gl.vertexAttribPointer(2, 2, gl.UNSIGNED_SHORT, false, s, 12);
      return vao;
    };
    this.pointVao = vertexVao(scene.points, scene.pointCount);
    this.fillVao = vertexVao(scene.fills, scene.fillCount);
    gl.bindVertexArray(null);
    this.pictures = scene.pictures.flatMap(({ box, image }) => (image ? { box, texture: pictureTexture(gl, image) } : []));

    // Pattern table.
    if (this.patternTexture) gl.deleteTexture(this.patternTexture);
    this.patternTexture = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, this.patternTexture);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    // Pattern p lives at texel ((p % PATTERNS_PER_ROW) * PATTERN_ROW, p / PATTERNS_PER_ROW):
    // the flat table, padded to whole texture rows, already has that layout.
    const width = PATTERN_ROW * PATTERNS_PER_ROW;
    const rows = Math.max(1, Math.ceil(scene.patternCount / PATTERNS_PER_ROW));
    const table = new Float32Array(width * rows);
    table.set(scene.patterns.subarray(0, Math.min(scene.patterns.length, table.length)));
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.R32F, width, rows, 0, gl.RED, gl.FLOAT, table);

    this.uploadLayers();
  }

  private uploadLayers() {
    const gl = this.gl;
    if (this.contextLost) return;
    if (!this.layerTexture) {
      this.layerTexture = gl.createTexture();
      gl.bindTexture(gl.TEXTURE_2D, this.layerTexture);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    }
    gl.bindTexture(gl.TEXTURE_2D, this.layerTexture);
    const rows = this.layerVisibility.length / 256;
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.R8, 256, rows, 0, gl.RED, gl.UNSIGNED_BYTE, this.layerVisibility);
  }

  // ── View ─────────────────────────────────────────────────────────────────

  getView(): ViewState {
    return { ...this.view };
  }

  onViewChange(listener: Listener<ViewState>): () => void {
    this.viewListeners.add(listener);
    return () => this.viewListeners.delete(listener);
  }

  /** Cursor position in drawing coordinates (absolute), or null when outside. */
  onCursor(listener: Listener<{ x: number; y: number } | null>): () => void {
    this.cursorListeners.add(listener);
    return () => this.cursorListeners.delete(listener);
  }

  private emitView() {
    const view = this.getView();
    for (const listener of this.viewListeners) listener(view);
  }

  fit(): void {
    const scene = this.scene;
    if (!scene) return;
    const scale = fitScale(scene.bounds, this.cssWidth, this.cssHeight);
    this.view = {
      scale,
      fitScale: scale,
      centerX: (scene.bounds[0] + scene.bounds[2]) / 2,
      centerY: (scene.bounds[1] + scene.bounds[3]) / 2,
    };
    this.requestRender();
    this.emitView();
  }

  /** Multiply the scale, keeping the drawing point under (px, py) in place. */
  zoomBy(factor: number, px = this.cssWidth / 2, py = this.cssHeight / 2): void {
    const { scale, fitScale: fit } = this.view;
    const next = Math.min(Math.max(scale * factor, fit * MIN_ZOOM), fit * MAX_ZOOM);
    if (next === scale) return;
    const before = this.screenToScene(px, py);
    this.view.scale = next;
    const after = this.screenToScene(px, py);
    this.view.centerX += before.x - after.x;
    this.view.centerY += before.y - after.y;
    this.requestRender();
    this.emitView();
  }

  /** Set zoom relative to fit (1 = fit). */
  setZoom(zoom: number): void {
    this.zoomBy((this.view.fitScale * zoom) / this.view.scale);
  }

  panBy(dx: number, dy: number): void {
    this.view.centerX -= dx / this.view.scale;
    this.view.centerY += dy / this.view.scale;
    this.requestRender();
    this.emitView();
  }

  /** Centre the view on an absolute drawing coordinate. */
  centerOn(x: number, y: number): void {
    if (!this.scene) return;
    this.view.centerX = x - this.scene.origin[0];
    this.view.centerY = y - this.scene.origin[1];
    this.requestRender();
    this.emitView();
  }

  /** CSS pixel position (relative to the canvas) to scene-relative coordinates. */
  screenToScene(px: number, py: number): { x: number; y: number } {
    return {
      x: this.view.centerX + (px - this.cssWidth / 2) / this.view.scale,
      y: this.view.centerY - (py - this.cssHeight / 2) / this.view.scale,
    };
  }

  // ── Rendering ────────────────────────────────────────────────────────────

  private resize() {
    const rect = this.canvas.parentElement?.getBoundingClientRect();
    if (!rect) return;
    const firstSize = this.cssWidth <= 1;
    const oldFit = this.view.fitScale;
    this.cssWidth = Math.max(1, rect.width);
    this.cssHeight = Math.max(1, rect.height);
    this.dpr = Math.min(window.devicePixelRatio || 1, 2);
    this.canvas.style.width = `${this.cssWidth}px`;
    this.canvas.style.height = `${this.cssHeight}px`;
    if (this.scene) {
      this.sizeCanvas();
      const newFit = fitScale(this.scene.bounds, this.cssWidth, this.cssHeight);
      if (firstSize) {
        this.fit();
      } else {
        // Keep the relative zoom when the container changes size.
        this.view.scale *= newFit / oldFit;
        this.view.fitScale = newFit;
        this.emitView();
      }
    }
    this.renderNow();
  }

  /**
   * Give the canvas its full resolution. Before there is a scene, one pixel
   * shows the background: new drawing buffers make the page wait for the GPU.
   */
  private sizeCanvas() {
    const width = Math.round(this.cssWidth * this.dpr);
    const height = Math.round(this.cssHeight * this.dpr);
    if (this.canvas.width !== width) this.canvas.width = width;
    if (this.canvas.height !== height) this.canvas.height = height;
    this.sizeLabelCanvas();
  }

  private sizeLabelCanvas() {
    const labels = this.labelCanvas;
    if (!labels) return;
    labels.width = this.canvas.width;
    labels.height = this.canvas.height;
    labels.style.width = this.canvas.style.width;
    labels.style.height = this.canvas.style.height;
  }

  /** Draw the scene's labels onto a 2D canvas, in the current colours. */
  private paintOverlay(ctx: CanvasRenderingContext2D, view: LabelView) {
    const scene = this.scene;
    if (!scene) return;
    const { background, paper, ink } = this.colors;
    const to255 = (c: number[]) => c.map((v) => v * 255);
    drawLabels(
      ctx,
      scene.labels,
      view,
      (layer) => this.isLayerIndexVisible(layer),
      to255(ink),
      to255(scene.paper ? paper : background),
    );
  }

  requestRender(): void {
    if (this.frame || this.destroyed) return;
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      this.renderNow();
    });
  }

  /**
   * Draw the scene once at the size of a usual page. The GPU driver then sets
   * up its smoothed drawing buffer and the shaders before a file is opened.
   */
  rehearse(): void {
    const [width, height] = [1600, 1000];
    this.canvas.width = width;
    this.canvas.height = height;
    this.draw(width, height, width, height, 1, { scale: height, fitScale: height, centerX: 0.5, centerY: 0.5 });
    this.gl.flush();
  }

  /** Draw immediately into the current framebuffer at the given size. */
  private draw(widthPx: number, heightPx: number, cssW: number, cssH: number, dpr: number, view: ViewState) {
    const gl = this.gl;
    const { programs } = this.surface;
    const scene = this.scene;
    const { background, paper, ink } = this.colors;
    gl.viewport(0, 0, widthPx, heightPx);
    gl.clearColor(background[0], background[1], background[2], 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    if (!scene) return;
    const center = [view.centerX, view.centerY];
    const surface = scene.paper ? paper : background;

    if (scene.paper) {
      gl.useProgram(programs.rect);
      gl.uniform4f(programs.rectU.uRect, scene.paper[0], scene.paper[1], scene.paper[2], scene.paper[3]);
      gl.uniform2f(programs.rectU.uCenter, center[0], center[1]);
      gl.uniform1f(programs.rectU.uScale, view.scale);
      gl.uniform2f(programs.rectU.uViewport, cssW, cssH);
      const dark = background[0] + background[1] + background[2] < 1.5;
      gl.uniform2f(programs.rectU.uOffsetPx, 3, -4);
      gl.uniform4f(programs.rectU.uColor, 0, 0, 0, dark ? 0.45 : 0.14);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
      gl.uniform2f(programs.rectU.uOffsetPx, 0, 0);
      gl.uniform4f(programs.rectU.uColor, paper[0], paper[1], paper[2], 1);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    }

    gl.activeTexture(gl.TEXTURE0);
    if (this.pictures.length > 0) {
      gl.useProgram(programs.picture);
      gl.uniform2f(programs.pictureU.uCenter, center[0], center[1]);
      gl.uniform1f(programs.pictureU.uScale, view.scale);
      gl.uniform2f(programs.pictureU.uViewport, cssW, cssH);
      gl.uniform1i(programs.pictureU.uPicture, 0);
      gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA); // their colours are multiplied with their opacity
      for (const { box, texture } of this.pictures) {
        gl.bindTexture(gl.TEXTURE_2D, texture);
        gl.uniform4f(programs.pictureU.uRect, box[0], box[1], box[2], box[3]);
        gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
      }
      gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
    }
    gl.bindTexture(gl.TEXTURE_2D, this.layerTexture);
    gl.activeTexture(gl.TEXTURE1);
    gl.bindTexture(gl.TEXTURE_2D, this.patternTexture);

    const vertexPass = (vao: WebGLVertexArrayObject | null, mode: number, count: number) => {
      if (!vao || count === 0) return;
      gl.useProgram(programs.vertex);
      gl.uniform2f(programs.vertU.uCenter, center[0], center[1]);
      gl.uniform1f(programs.vertU.uScale, view.scale);
      gl.uniform2f(programs.vertU.uViewport, cssW, cssH);
      gl.uniform1f(programs.vertU.uDpr, dpr);
      gl.uniform1f(programs.vertU.uPointSize, POINT_SIZE);
      gl.uniform1f(programs.vertU.uRound, mode === gl.POINTS ? 1 : 0);
      gl.uniform1i(programs.vertU.uLayers, 0);
      gl.uniform3f(programs.vertU.uInk, ink[0], ink[1], ink[2]);
      gl.uniform3f(programs.vertU.uSurface, surface[0], surface[1], surface[2]);
      gl.bindVertexArray(vao);
      gl.drawArrays(mode, 0, count);
    };
    vertexPass(this.fillVao, gl.TRIANGLES, scene.fillCount);

    if (this.segmentVao && scene.segmentCount > 0) {
      gl.useProgram(programs.segment);
      gl.uniform2f(programs.segU.uCenter, center[0], center[1]);
      gl.uniform1f(programs.segU.uScale, view.scale);
      gl.uniform2f(programs.segU.uViewport, cssW, cssH);
      gl.uniform1f(programs.segU.uDpr, dpr);
      // Lineweights only mean something on sheets; AutoCAD's display maps
      // 0.25 mm to about one pixel.
      gl.uniform1f(programs.segU.uLineweightScale, this.lineweights && scene.paper ? 4 : 0);
      gl.uniform1i(programs.segU.uLayers, 0);
      gl.uniform1i(programs.segU.uPatterns, 1);
      gl.uniform3f(programs.segU.uInk, ink[0], ink[1], ink[2]);
      gl.uniform3f(programs.segU.uSurface, surface[0], surface[1], surface[2]);
      gl.bindVertexArray(this.segmentVao);
      gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, scene.segmentCount);
    }
    vertexPass(this.pointVao, gl.POINTS, scene.pointCount);
    gl.bindVertexArray(null);
  }

  renderNow(): void {
    if (this.contextLost || this.destroyed) return;
    this.draw(this.canvas.width, this.canvas.height, this.cssWidth, this.cssHeight, this.dpr, this.view);
    const ctx = this.labelCanvas?.getContext('2d');
    if (ctx) {
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.clearRect(0, 0, this.canvas.width, this.canvas.height);
      this.paintOverlay(ctx, {
        centerX: this.view.centerX,
        centerY: this.view.centerY,
        scale: this.view.scale * this.dpr,
        width: this.canvas.width,
        height: this.canvas.height,
      });
    }
  }

  /**
   * Render the whole drawing off screen at `width` x `height` pixels and
   * return the pixels as a canvas. The live view is not disturbed.
   */
  renderImage(width: number, height: number, palette?: CadPalette): HTMLCanvasElement {
    const gl = this.gl;
    const scene = this.scene;
    if (!scene) throw new Error('Nothing to export.');
    const max = gl.getParameter(gl.MAX_RENDERBUFFER_SIZE) as number;
    const shrink = Math.min(1, max / Math.max(width, height));
    const w = Math.max(1, Math.floor(width * shrink));
    const h = Math.max(1, Math.floor(height * shrink));
    const savedColors = this.colors;
    if (palette) {
      this.colors = {
        background: parseColor(palette.background),
        paper: parseColor(palette.paper),
        ink: parseColor(palette.ink),
      };
    }
    const renderbuffer = gl.createRenderbuffer();
    const framebuffer = gl.createFramebuffer();
    try {
      gl.bindRenderbuffer(gl.RENDERBUFFER, renderbuffer);
      gl.renderbufferStorage(gl.RENDERBUFFER, gl.RGBA8, w, h);
      gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
      gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.RENDERBUFFER, renderbuffer);
      const scale = fitScale(scene.bounds, w, h, 0.03);
      const view = {
        scale,
        fitScale: scale,
        centerX: (scene.bounds[0] + scene.bounds[2]) / 2,
        centerY: (scene.bounds[1] + scene.bounds[3]) / 2,
      };
      this.draw(w, h, w, h, 1, view);
      const pixels = new Uint8Array(w * h * 4);
      gl.readPixels(0, 0, w, h, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
      const out = document.createElement('canvas');
      out.width = w;
      out.height = h;
      const ctx = out.getContext('2d')!;
      const image = ctx.createImageData(w, h);
      const row = w * 4;
      for (let y = 0; y < h; y++) {
        image.data.set(pixels.subarray((h - 1 - y) * row, (h - y) * row), y * row);
      }
      ctx.putImageData(image, 0, 0);
      this.paintOverlay(ctx, { centerX: view.centerX, centerY: view.centerY, scale, width: w, height: h });
      return out;
    } finally {
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
      gl.deleteFramebuffer(framebuffer);
      gl.deleteRenderbuffer(renderbuffer);
      this.colors = savedColors;
      this.renderNow();
    }
  }

  // ── Input ────────────────────────────────────────────────────────────────

  private localPoint(event: { clientX: number; clientY: number }) {
    const rect = this.canvas.getBoundingClientRect();
    return { x: event.clientX - rect.left, y: event.clientY - rect.top };
  }

  private bindInput() {
    const canvas = this.canvas;
    const { signal } = this.listening;
    canvas.addEventListener('wheel', this.onWheel, { passive: false, signal });
    canvas.addEventListener('pointerdown', this.onPointerDown, { signal });
    canvas.addEventListener('pointermove', this.onPointerMove, { signal });
    canvas.addEventListener('pointerup', this.onPointerUp, { signal });
    canvas.addEventListener('pointercancel', this.onPointerUp, { signal });
    canvas.addEventListener('pointerleave', this.onPointerLeave, { signal });
    canvas.addEventListener('dblclick', this.onDoubleClick, { signal });
    canvas.addEventListener('contextmenu', this.onContextMenu, { signal });
  }

  private onWheel = (event: WheelEvent) => {
    event.preventDefault();
    const { x, y } = this.localPoint(event);
    const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? this.cssHeight : 1;
    const delta = Math.max(-300, Math.min(300, event.deltaY * unit));
    this.zoomBy(Math.exp(-delta * 0.0022), x, y);
  };

  private onPointerDown = (event: PointerEvent) => {
    if (event.pointerType === 'mouse' && event.button !== 0 && event.button !== 1) return;
    if (event.button === 1) event.preventDefault();
    this.canvas.setPointerCapture(event.pointerId);
    this.pointers.set(event.pointerId, this.localPoint(event));
    if (this.pointers.size === 2) this.pinchDistance = this.currentPinch().distance;
    this.canvas.classList.add('uv-dragging');
  };

  private currentPinch() {
    const [a, b] = [...this.pointers.values()];
    return { distance: Math.hypot(a.x - b.x, a.y - b.y), x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 };
  }

  private onPointerMove = (event: PointerEvent) => {
    const point = this.localPoint(event);
    const previous = this.pointers.get(event.pointerId);
    if (previous) {
      if (this.pointers.size === 1) {
        this.panBy(point.x - previous.x, point.y - previous.y);
      } else if (this.pointers.size === 2) {
        const before = this.currentPinch();
        this.pointers.set(event.pointerId, point);
        const after = this.currentPinch();
        if (this.pinchDistance > 0 && after.distance > 0) {
          this.zoomBy(after.distance / before.distance, after.x, after.y);
          this.panBy(after.x - before.x, after.y - before.y);
        }
        return;
      }
      this.pointers.set(event.pointerId, point);
    }
    if (this.cursorListeners.size && this.scene) {
      const scenePoint = this.screenToScene(point.x, point.y);
      const absolute = { x: scenePoint.x + this.scene.origin[0], y: scenePoint.y + this.scene.origin[1] };
      for (const listener of this.cursorListeners) listener(absolute);
    }
  };

  private onPointerUp = (event: PointerEvent) => {
    this.pointers.delete(event.pointerId);
    if (this.pointers.size < 2) this.pinchDistance = 0;
    if (this.pointers.size === 0) this.canvas.classList.remove('uv-dragging');
  };

  private onPointerLeave = () => {
    if (this.pointers.size === 0) for (const listener of this.cursorListeners) listener(null);
  };

  private onDoubleClick = () => this.fit();

  private onContextMenu = (event: Event) => event.preventDefault();

  private onContextLost = (event: Event) => {
    event.preventDefault();
    this.contextLost = true;
    this.segmentVao = this.pointVao = this.fillVao = null;
    this.buffers = [];
    this.layerTexture = this.patternTexture = null;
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
    this.resizeObserver.disconnect();
    this.releaseBuffers();
    const gl = this.gl;
    for (const texture of [this.layerTexture, this.patternTexture]) if (texture) gl.deleteTexture(texture);
    this.listening.abort();
    this.canvas.classList.remove('uv-dragging');
    this.canvas.remove();
    returnSurface(this.surface);
    this.labelCanvas?.remove();
    this.viewListeners.clear();
    this.cursorListeners.clear();
  }
}
