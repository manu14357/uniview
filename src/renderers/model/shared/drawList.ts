/** The browser's way to draw many ranges with one call. Firefox has none. */
export type MultiDraw = NonNullable<ReturnType<typeof multiDraw>>;

interface MultiDrawExtension {
  multiDrawArraysInstancedWEBGL(
    mode: number,
    firsts: Int32Array,
    firstsOffset: number,
    counts: Int32Array,
    countsOffset: number,
    instances: Int32Array,
    instancesOffset: number,
    drawCount: number,
  ): void;
  multiDrawElementsInstancedWEBGL(
    mode: number,
    counts: Int32Array,
    countsOffset: number,
    type: number,
    offsets: Int32Array,
    offsetsOffset: number,
    instances: Int32Array,
    instancesOffset: number,
    drawCount: number,
  ): void;
}

export function multiDraw(gl: WebGL2RenderingContext): MultiDrawExtension | null {
  return gl.getExtension('WEBGL_multi_draw') as MultiDrawExtension | null;
}

/**
 * Ranges of the same arrays that are drawn one after the other. If the vertices
 * say of which mesh they are, nothing is set in between: that is what makes
 * thousands of small parts slow.
 */
export class DrawList {
  length = 0;
  isMarked = false;
  private meshes = new Int32Array(64);
  private starts = new Int32Array(64);
  private counts = new Int32Array(64);
  private placed = new Int32Array(64);
  /** From one index to the next, or from one point: indices are given in bytes. */
  private readonly step: 1 | 4;

  constructor(
    readonly array: WebGLVertexArrayObject,
    private readonly mode: number,
    private readonly isIndexed: boolean,
  ) {
    this.step = isIndexed ? 4 : 1;
  }

  /** Adds a range of a mesh, which is drawn `placed` times. One that goes on where the last one ends becomes a part of it. */
  add(mesh: number, start: number, count: number, placed: number): void {
    const from = start * this.step;
    const last = this.length - 1;
    if (
      this.isMarked &&
      last >= 0 &&
      placed === 1 &&
      this.placed[last] === 1 &&
      this.starts[last] + this.counts[last] * this.step === from
    ) {
      this.counts[last] += count;
      return;
    }
    if (this.length === this.starts.length) this.grow();
    this.meshes[this.length] = mesh;
    this.starts[this.length] = from;
    this.counts[this.length] = count;
    this.placed[this.length++] = placed;
  }

  private grow() {
    const larger = (numbers: Int32Array) => {
      const more = new Int32Array(numbers.length * 2);
      more.set(numbers);
      return more;
    };
    this.meshes = larger(this.meshes);
    this.starts = larger(this.starts);
    this.counts = larger(this.counts);
    this.placed = larger(this.placed);
  }

  /** Draws all of it and is empty again. `setMesh` sets which mesh comes, or null if the vertices say it. */
  draw(gl: WebGL2RenderingContext, multi: MultiDraw | null, setMesh: (mesh: number | null) => void): void {
    const { mode, meshes, starts, counts, placed, length, isMarked } = this;
    this.length = 0;
    gl.bindVertexArray(this.array);
    if (isMarked) setMesh(null);
    if (isMarked && multi && length > 1) {
      if (this.isIndexed) multi.multiDrawElementsInstancedWEBGL(mode, counts, 0, gl.UNSIGNED_INT, starts, 0, placed, 0, length);
      else multi.multiDrawArraysInstancedWEBGL(mode, starts, 0, counts, 0, placed, 0, length);
      return;
    }
    for (let i = 0; i < length; i++) {
      if (!isMarked) setMesh(meshes[i]);
      if (this.isIndexed) gl.drawElementsInstanced(mode, counts[i], gl.UNSIGNED_INT, starts[i], placed[i]);
      else gl.drawArraysInstanced(mode, starts[i], counts[i], placed[i]);
    }
  }
}
