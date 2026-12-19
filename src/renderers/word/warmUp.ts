const W = 'http://schemas.openxmlformats.org/wordprocessingml/2006/main';
const PACKAGE = 'http://schemas.openxmlformats.org/package/2006';
const OFFICE = 'http://schemas.openxmlformats.org/officeDocument/2006';

/** A zip archive of text files that are not compressed. */
function archive(files: Record<string, string>): Uint8Array {
  const encoder = new TextEncoder();
  const bytes: number[] = [];
  const directory: number[] = [];
  const pair = (value: number) => [value & 255, (value >> 8) & 255];
  const quad = (value: number) => [...pair(value & 0xffff), ...pair(value >>> 16)];
  for (const [name, text] of Object.entries(files)) {
    const [nameBytes, data] = [encoder.encode(name), encoder.encode(text)];
    // Version, flags, method, time, date, checksum (nobody looks), sizes, lengths.
    const common = [...pair(20), ...Array(12).fill(0), ...quad(data.length), ...quad(data.length), ...pair(nameBytes.length), 0, 0];
    directory.push(0x50, 0x4b, 1, 2, ...pair(20), ...common, ...Array(10).fill(0), ...quad(bytes.length), ...nameBytes);
    bytes.push(0x50, 0x4b, 3, 4, ...common, ...nameBytes, ...data);
  }
  const count = pair(Object.keys(files).length);
  const end = [0x50, 0x4b, 5, 6, 0, 0, 0, 0, ...count, ...count, ...quad(directory.length), ...quad(bytes.length), 0, 0];
  return Uint8Array.from([...bytes, ...directory, ...end]);
}

/**
 * A document with what most documents have: styles, a list, a table, a header
 * and some pages of text. The engine shows it before the first file comes, so
 * that the browser has optimised it by then.
 */
export function warmUpFile(): Uint8Array {
  const run = (text: string, looks = '') => `<w:r><w:rPr>${looks}</w:rPr><w:t xml:space="preserve">${text}</w:t></w:r>`;
  const paragraph = (content: string, looks = '') => `<w:p><w:pPr>${looks}</w:pPr>${content}</w:p>`;
  const sentence = 'The quick brown fox jumps over the lazy dog, and the dog does not mind at all. ';
  const text = Array.from({ length: 16 }, (_, i) =>
    paragraph(
      run(sentence) + run(sentence, '<w:b/><w:color w:val="1F4E79"/>') + run(sentence, '<w:i/><w:sz w:val="20"/>'),
      i % 4 ? `<w:jc w:val="${i % 2 ? 'both' : 'left'}"/>` : '<w:pStyle w:val="List"/>',
    ),
  ).join('');
  const cell = (content: string) =>
    `<w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/></w:tcPr>${paragraph(run(content))}</w:tc>`;
  const row = `<w:tr>${cell('First')}${cell(sentence)}${cell('1,234.50')}</w:tr>`;
  const edges = ['top', 'left', 'bottom', 'right', 'insideH', 'insideV'];
  const borders = edges.map((edge) => `<w:${edge} w:val="single" w:sz="4"/>`).join('');
  const table = `<w:tbl><w:tblPr><w:tblBorders>${borders}</w:tblBorders></w:tblPr>${row.repeat(8)}</w:tbl>`;
  const font = '<w:rFonts w:ascii="Calibri" w:hAnsi="Calibri"/><w:sz w:val="22"/>';
  const relationship = (id: number, type: string, target: string) =>
    `<Relationship Id="rId${id}" Type="${OFFICE}/relationships/${type}" Target="${target}"/>`;
  const relationships = (content: string) =>
    `<Relationships xmlns="${PACKAGE}/relationships">${content}</Relationships>`;
  return archive({
    '_rels/.rels': relationships(relationship(1, 'officeDocument', 'word/document.xml')),
    'word/_rels/document.xml.rels': relationships(
      relationship(1, 'styles', 'styles.xml') + relationship(2, 'numbering', 'numbering.xml') + relationship(3, 'header', 'header1.xml'),
    ),
    'word/styles.xml': `<w:styles xmlns:w="${W}"><w:docDefaults><w:rPrDefault><w:rPr>${font}</w:rPr></w:rPrDefault></w:docDefaults><w:style w:type="paragraph" w:styleId="List"><w:pPr><w:numPr><w:numId w:val="1"/></w:numPr></w:pPr></w:style></w:styles>`,
    'word/numbering.xml': `<w:numbering xmlns:w="${W}"><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>`,
    'word/header1.xml': `<w:hdr xmlns:w="${W}">${paragraph(run('Header'))}</w:hdr>`,
    'word/document.xml': `<w:document xmlns:w="${W}" xmlns:r="${OFFICE}/relationships"><w:body>${text}${table}${text}<w:sectPr><w:headerReference w:type="default" r:id="rId3"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708"/></w:sectPr></w:body></w:document>`,
  });
}
