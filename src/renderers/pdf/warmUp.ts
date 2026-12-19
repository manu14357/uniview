/**
 * A page with what most pages have: text, lines, filled shapes and a clip. The
 * engine draws it before the first file comes, so that the browser has
 * optimised it by then.
 */
export function warmUpPdf(): Uint8Array {
  const lines = Array.from(
    { length: 24 },
    (_, i) => `BT /F${(i % 2) + 1} ${8 + (i % 4)} Tf 12 ${290 - i * 11} Td (The quick brown fox jumps over the lazy dog, ${i} times.) Tj ET`,
  );
  const content = [
    '0.9 0.95 1 rg 10 10 200 40 re f',
    '0.2 0.4 0.8 RG 1.5 w 10 60 m 80 90 140 30 210 60 c S',
    'q 20 20 60 60 re W n 1 0.6 0 rg 50 50 m 90 50 90 90 50 90 c h f Q',
    '0 g',
    ...lines,
  ].join('\n');
  const font = (name: string) => `<< /Type /Font /Subtype /Type1 /BaseFont /${name} >>`;
  const objects = [
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Kids [3 0 R] /Count 1 >>',
    `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 300] /Contents 4 0 R /Resources << /Font << /F1 ${font('Helvetica')} /F2 ${font('Times-Roman')} >> >> >>`,
    `<< /Length ${content.length} >>\nstream\n${content}\nendstream`,
  ];
  let file = '%PDF-1.4\n';
  const offsets = objects.map((object, i) => {
    const offset = file.length;
    file += `${i + 1} 0 obj\n${object}\nendobj\n`;
    return offset;
  });
  const xref = file.length;
  const entries = offsets.map((offset) => `${String(offset).padStart(10, '0')} 00000 n \n`).join('');
  file += `xref\n0 5\n0000000000 65535 f \n${entries}trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF`;
  return new TextEncoder().encode(file);
}
