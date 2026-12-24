/** What the GPU is given at once, in triangles: at first, at least and at most. */
const FIRST = 2e6;
const LEAST = 0.3e6;
const MOST = 8e6;
const FRAME_MS = 16;
/** What it takes to draw a mesh at all, in triangles. */
export const DRAW_COST = 500;
/** A drawing says after about so much that it can be interrupted. */
export const STEP_COST = LEAST / 2;

/** Draws a picture bit by bit: says how much each bit was, and is told when others have drawn meanwhile. */
export type Drawing = Generator<number, void, boolean>;

interface Target {
  width: number;
  height: number;
  drawn: WebGLFramebuffer;
  buffers: WebGLRenderbuffer[];
  /** The picture without its samples. */
  resolved: WebGLFramebuffer;
  texture: WebGLTexture;
}

/**
 * Draws a picture that the GPU needs long for beside the one on the screen, a
 * little per frame. So whatever the user does meanwhile is answered at once.
 */
export class SlowPicture {
  private target: Target | null = null;
  private isDrawing = false;
  private frame = 0;
  private fence: WebGLSync | null = null;
  private sent = 0;
  private budget = FIRST;
  private given = 0;
  /** Of its fastest bit: the others may have waited for something else. */
  private speed = 0;
  private wasLate = false;

  constructor(private readonly gl: WebGL2RenderingContext) {}

  /** What the GPU can draw in a frame, if some bits took it longer than that. */
  get perFrame(): number {
    return this.wasLate ? this.speed * FRAME_MS : Infinity;
  }

  start(
    width: number,
    height: number,
    [red, green, blue]: readonly [number, number, number],
    drawing: Drawing,
    done: (picture: WebGLTexture) => void,
  ): void {
    this.stop();
    this.isDrawing = true;
    const gl = this.gl;
    const target = this.targetOf(width, height);
    let isNew = true;
    const step = () => {
      if (!this.hasDrawn()) {
        this.frame = requestAnimationFrame(step);
        return;
      }
      gl.bindFramebuffer(gl.FRAMEBUFFER, target.drawn);
      gl.disable(gl.SCISSOR_TEST);
      gl.viewport(0, 0, width, height);
      if (isNew) {
        gl.depthMask(true);
        gl.clearColor(red, green, blue, 1);
        gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
        isNew = false;
      }
      let next = drawing.next(true);
      this.given = 0;
      for (; !next.done && (this.given += next.value) < this.budget; ) next = drawing.next(false);
      if (next.done) {
        this.isDrawing = false;
        gl.bindFramebuffer(gl.READ_FRAMEBUFFER, target.drawn);
        gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, target.resolved);
        gl.blitFramebuffer(0, 0, width, height, 0, 0, width, height, gl.COLOR_BUFFER_BIT, gl.NEAREST);
        done(target.texture);
        return;
      }
      this.fence = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
      this.sent = performance.now();
      gl.flush();
      this.frame = requestAnimationFrame(step);
    };
    this.frame = requestAnimationFrame(step);
  }

  /** Whether the GPU is done with the last bit. Its time says how large the next one can be. */
  private hasDrawn(): boolean {
    const { gl, fence } = this;
    if (!fence) return true;
    if (gl.clientWaitSync(fence, 0, 0) === gl.TIMEOUT_EXPIRED) return false;
    this.dropFence();
    const took = performance.now() - this.sent;
    this.wasLate ||= took > 28;
    this.speed = Math.max(this.speed, this.given / took);
    if (took > 28) this.budget = Math.max(this.budget / 2, LEAST);
    else if (took < 20) this.budget = Math.min(this.budget * 1.5, MOST);
    return true;
  }

  private dropFence() {
    this.gl.deleteSync(this.fence);
    this.fence = null;
  }

  private targetOf(width: number, height: number): Target {
    if (this.target?.width === width && this.target.height === height) return this.target;
    this.releaseTarget();
    const gl = this.gl;
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    const samples = gl.getParameter(gl.SAMPLES) as number;
    const drawn = gl.createFramebuffer()!;
    gl.bindFramebuffer(gl.FRAMEBUFFER, drawn);
    const buffers = [
      [gl.RGBA8, gl.COLOR_ATTACHMENT0],
      [gl.DEPTH_COMPONENT24, gl.DEPTH_ATTACHMENT],
    ].map(([format, place]) => {
      const buffer = gl.createRenderbuffer()!;
      gl.bindRenderbuffer(gl.RENDERBUFFER, buffer);
      gl.renderbufferStorageMultisample(gl.RENDERBUFFER, samples, format, width, height);
      gl.framebufferRenderbuffer(gl.FRAMEBUFFER, place, gl.RENDERBUFFER, buffer);
      return buffer;
    });
    const texture = gl.createTexture()!;
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA8, width, height);
    const resolved = gl.createFramebuffer()!;
    gl.bindFramebuffer(gl.FRAMEBUFFER, resolved);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, texture, 0);
    return (this.target = { width, height, drawn, buffers, resolved, texture });
  }

  /** The picture is not wanted any more. */
  stop(): void {
    if (!this.isDrawing) return;
    cancelAnimationFrame(this.frame);
    this.isDrawing = false;
  }

  private releaseTarget() {
    const { gl, target } = this;
    this.target = null;
    if (!target) return;
    gl.deleteFramebuffer(target.drawn);
    gl.deleteFramebuffer(target.resolved);
    gl.deleteTexture(target.texture);
    for (const buffer of target.buffers) gl.deleteRenderbuffer(buffer);
  }

  release(): void {
    this.stop();
    if (this.fence) this.dropFence();
    this.releaseTarget();
  }

  /** The GPU has lost it. */
  forget(): void {
    this.stop();
    this.fence = null;
    this.target = null;
  }
}
