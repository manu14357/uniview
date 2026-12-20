import JSZip from 'jszip';

const OFFICE = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
const links = (kind: string, target: string) =>
  `<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="${OFFICE}/${kind}" Target="${target}"/></Relationships>`;

const ROWS = [
  [3, 5, -2, 8, 4],
  [1, 4, 2, 6, 9],
  [7, -3, 0, -5, 2],
];

/** A small `.xlsx` file with red sparklines beside its numbers: columns, a line, and wins and losses. */
export function sparklineWorkbook(): Promise<Buffer> {
  const name = (row: number, col: number) => 'ABCDEF'[col] + (row + 1);
  const cells = ROWS.map((row, r) => `<row r="${r + 1}">${row.map((n, c) => `<c r="${name(r, c)}"><v>${n}</v></c>`).join('')}</row>`).join('');
  const group = (kind: string, row: number) =>
    `<x14:sparklineGroup type="${kind}" lineWeight="2.25" displayEmptyCellsAs="gap"><x14:colorSeries rgb="FFFF0000"/><x14:sparklines><x14:sparkline><xm:f>Trend!${name(row, 0)}:${name(row, 4)}</xm:f><xm:sqref>${name(row, 5)}</xm:sqref></x14:sparkline></x14:sparklines></x14:sparklineGroup>`;
  const groups = ['column', 'line', 'stacked'].map(group).join('');
  const zip = new JSZip();
  zip.file('[Content_Types].xml', '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/></Types>');
  zip.file('_rels/.rels', links('officeDocument', 'xl/workbook.xml'));
  zip.file('xl/workbook.xml', `<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="${OFFICE}"><sheets><sheet name="Trend" sheetId="1" r:id="r1"/></sheets></workbook>`);
  zip.file('xl/_rels/workbook.xml.rels', links('worksheet', 'worksheets/sheet1.xml'));
  zip.file(
    'xl/worksheets/sheet1.xml',
    `<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>${cells}</sheetData><extLst><ext xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" uri="{05C60535-1F16-4fd2-B633-F4F36F0B64E0}"><x14:sparklineGroups xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main">${groups}</x14:sparklineGroups></ext></extLst></worksheet>`,
  );
  return zip.generateAsync({ type: 'nodebuffer' });
}
