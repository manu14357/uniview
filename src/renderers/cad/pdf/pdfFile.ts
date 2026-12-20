/**
 * The outer shell of a PDF file: numbered objects, their offsets, and the
 * trailer that leads to them. What the objects say is up to the caller.
 */

/** Pack data the way `/FlateDecode` reads it; null where the browser cannot. */
async function deflate(data: Blob): Promise<Blob | null> {
  if (typeof CompressionStream === 'undefined') return null;
  return new Response(data.stream().pipeThrough(new CompressionStream('deflate'))).blob();
}

/** A text string in UTF-16, which every reader understands in any language. */
export function pdfText(text: string): string {
  return `<FEFF${utf16Hex(text)}>`;
}

/** UTF-16 big-endian code units as hexadecimal digits. */
export function utf16Hex(text: string): string {
  let hex = '';
  for (let i = 0; i < text.length; i++) hex += text.charCodeAt(i).toString(16).padStart(4, '0');
  return hex;
}

/** `D:20260131235959Z` */
function pdfDate(date: Date): string {
  return `(D:${date.toISOString().replace(/\.\d+Z$/, 'Z').replace(/[-:T]/g, '')})`;
}

export interface PdfInfo {
  title: string;
  created: Date;
}

export class PdfFile {
  private readonly bodies: (string | Blob)[] = [];

  /** Number for an object that is written later. */
  reserve(): number {
    return this.bodies.push('null');
  }

  /** Write a reserved object. The text must be plain ASCII. */
  set(id: number, body: string): void {
    this.bodies[id - 1] = body;
  }

  add(body: string): number {
    const id = this.reserve();
    this.set(id, body);
    return id;
  }

  /** Add a data stream, packed. `entries` go into its dictionary. */
  async addStream(entries: string, data: Blob): Promise<number> {
    const id = this.reserve();
    const packed = await deflate(data);
    const content = packed ?? data;
    const filter = packed ? ' /Filter /FlateDecode' : '';
    this.bodies[id - 1] = new Blob([
      `<< ${entries}${filter} /Length ${content.size} >>\nstream\n`,
      content,
      '\nendstream',
    ]);
    return id;
  }

  /** The whole file, opening at the `/Catalog` object `root`. */
  finish(root: number, info: PdfInfo): Blob {
    const about = this.add(
      `<< /Title ${pdfText(info.title)} /Creator (UniView) /Producer (UniView) /CreationDate ${pdfDate(info.created)} >>`,
    );
    const parts: (string | Blob)[] = [];
    let size = 0;
    const write = (part: string | Blob) => {
      parts.push(part);
      size += typeof part === 'string' ? part.length : part.size;
    };
    write('%PDF-1.7\n');
    // Bytes above 127 tell mail and transfer programs that this is not text.
    write(new Blob([new Uint8Array([0x25, 0xe2, 0xe3, 0xcf, 0xd3, 0x0a])]));
    const offsets = this.bodies.map((body, index) => {
      const offset = size;
      write(`${index + 1} 0 obj\n`);
      write(body);
      write('\nendobj\n');
      return offset;
    });
    const table = size;
    const entries = offsets.map((offset) => `${String(offset).padStart(10, '0')} 00000 n \n`).join('');
    const count = offsets.length + 1;
    write(`xref\n0 ${count}\n0000000000 65535 f \n${entries}`);
    write(`trailer\n<< /Size ${count} /Root ${root} 0 R /Info ${about} 0 R >>\nstartxref\n${table}\n%%EOF\n`);
    return new Blob(parts, { type: 'application/pdf' });
  }
}
