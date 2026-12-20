// The demo's sample PDF, written with the PDF writer of the CAD export.
// Node reads the writer as it is: from 22.18 on it leaves out the types itself.
import { PdfFile } from '../src/renderers/cad/pdf/pdfFile.ts';

const MM = 72 / 25.4;
const BLUE = [37, 99, 235];
const DARK = [30, 30, 30];
const GREY = [120, 120, 120];

/** Widths of Helvetica's characters from the space to the tilde, in thousandths of its size. */
const WIDTHS = [
  278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556,
  556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778,
  722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222,
  500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];
const widthOf = (text, size) => ([...text].reduce((sum, ch) => sum + WIDTHS[ch.charCodeAt(0) - 32], 0) / 1000) * size;
const number = (value) => String(Math.round(value * 1000) / 1000);
const color = (rgb) => rgb.map((v) => number(v / 255)).join(' ');

/** A page, in millimetres from its top left corner. */
class Page {
  operators = [];
  links = [];

  constructor(width, height) {
    this.width = width;
    this.height = height;
  }

  at(x, y) {
    return `${number(x * MM)} ${number((this.height - y) * MM)}`;
  }

  text(text, x, y, { size = 11, bold = false, rgb = DARK, right = false } = {}) {
    const start = right ? x - widthOf(text, size) / MM : x;
    const escaped = text.replace(/[\\()]/g, '\\$&');
    this.operators.push(`${color(rgb)} rg BT /${bold ? 'B' : 'R'} ${size} Tf ${this.at(start, y)} Td (${escaped}) Tj ET`);
  }

  /** Text broken into lines; gives how many there are. */
  paragraph(text, x, y, width) {
    const lines = [''];
    for (const word of text.trim().split(/\s+/)) {
      const longer = `${lines.at(-1)} ${word}`.trim();
      if (widthOf(longer, 11) <= width * MM) lines[lines.length - 1] = longer;
      else lines.push(word);
    }
    lines.forEach((line, i) => this.text(line, x, y + (i * 11 * 1.15) / MM));
    return lines.length;
  }

  box(x, y, width, height, rgb) {
    this.operators.push(`${color(rgb)} rg ${this.at(x, y + height)} ${number(width * MM)} ${number(height * MM)} re f`);
  }

  circle(x, y, radius) {
    const k = radius * 0.5523;
    const curve = (...points) => points.map(([dx, dy]) => this.at(x + dx, y + dy)).join(' ') + ' c';
    this.operators.push(
      [
        `${color(BLUE)} RG 0.57 w ${this.at(x + radius, y)} m`,
        curve([radius, k], [k, radius], [0, radius]),
        curve([-k, radius], [-radius, k], [-radius, 0]),
        curve([-radius, -k], [-k, -radius], [0, -radius]),
        curve([k, -radius], [radius, -k], [radius, 0]),
        's',
      ].join(' '),
    );
  }

  /** `target` is a web address or the number of a page. */
  link(text, x, y, target) {
    this.text(text, x, y, { rgb: BLUE });
    this.links.push({ target, area: `${this.at(x, y + 1)} ${this.at(x + widthOf(text, 11) / MM, y - 4)}` });
  }
}

function section(title, number, body) {
  const page = new Page(210, 297);
  page.box(0, 0, 210, 28, BLUE);
  page.text(title, 18, 18, { size: 20, bold: true, rgb: [255, 255, 255] });
  body(page);
  page.text(`Page ${number}`, 190, 287, { size: 9, rgb: GREY, right: true });
  return page;
}

function brief(page) {
  page.paragraph(
    'UniView shows 3D CAD models, DWG drawings, PDF, Word, Excel, PowerPoint, images and email in one React component. ' +
      'This brief is a sample PDF generated for the demo. Select this text to see the text layer, or use the links below.',
    18,
    42,
    174,
  );
  page.text('Supported formats', 18, 66, { bold: true });
  const formats = [
    ['3D CAD', 'SolidWorks, Inventor, NX, Creo, CATIA, STEP, JT and more'],
    ['2D CAD', 'DWG, DXF'],
    ['Documents', 'PDF, DOCX, DOC, PPTX, PPT, RTF'],
    ['Spreadsheets', 'XLSX, XLSM, XLSB, XLS, ODS, CSV, TSV'],
    ['Images', 'PNG, JPEG, GIF, WebP, AVIF, BMP, ICO, SVG, TIFF'],
    ['Email', 'EML, MSG, MBOX, EMLX, MHT, winmail.dat'],
    ['Text', 'TXT, Markdown, JSON, XML, YAML, logs, HTML'],
  ];
  formats.forEach(([family, names], i) => {
    const y = 76 + i * 9;
    page.box(18, y - 6, 174, 9, i % 2 ? [255, 255, 255] : [243, 246, 252]);
    page.text(family, 22, y);
    page.text(names, 70, y);
  });
  page.link('Project on GitHub', 18, 150, 'https://github.com/manu14357/uniview');
  page.link('Jump to page 3', 80, 150, 3);
  page.text('Formats in each family', 18, 170, { bold: true });
  const bars = [
    ['3D CAD', 18],
    ['Images', 9],
    ['Spreadsheets', 7],
    ['Documents', 6],
    ['Email', 6],
  ];
  bars.forEach(([label, count], i) => {
    const y = 180 + i * 12;
    page.text(label, 18, y + 5);
    page.box(60, y, (count / 18) * 110, 7, [96, 165, 250]);
    page.text(String(count), 62 + (count / 18) * 110, y + 5);
  });
}

function landscape() {
  const page = new Page(297, 210);
  page.box(0, 0, 297, 28, BLUE);
  page.text('A landscape page', 18, 18, { size: 20, bold: true, rgb: [255, 255, 255] });
  page.text('Pages can differ in size and orientation; the viewer lays each one out at its own size.', 18, 44);
  for (let i = 0; i < 12; i++) page.circle(40 + i * 20, 110, 6 + i);
  page.text('Page 2', 280, 200, { size: 9, rgb: GREY, right: true });
  return page;
}

function filler(page) {
  const paragraph =
    'Lorem ipsum dolor sit amet, consectetur adipiscing elit. Integer posuere erat a ante venenatis dapibus. ' +
    'Maecenas faucibus mollis interdum. Cras justo odio, dapibus ac facilisis in, egestas eget quam. ';
  let y = 42;
  for (let k = 0; k < 9; k++) y += page.paragraph(paragraph.repeat(2), 18, y, 174) * 5 + 6;
}

export async function productBrief() {
  const sheets = [section('UniView product brief', 1, brief), landscape()];
  for (let number = 3; number <= 8; number++) sheets.push(section(`Section ${number - 1}`, number, filler));

  const file = new PdfFile();
  const pages = file.reserve();
  const font = (name) => file.add(`<< /Type /Font /Subtype /Type1 /BaseFont /${name} /Encoding /WinAnsiEncoding >>`);
  const fonts = `/R ${font('Helvetica')} 0 R /B ${font('Helvetica-Bold')} 0 R`;
  const ids = sheets.map(() => file.reserve());
  for (const [i, sheet] of sheets.entries()) {
    const content = await file.addStream('', new Blob([sheet.operators.join('\n')]));
    const links = sheet.links.map(({ target, area }) => {
      const action =
        typeof target === 'number' ? `/Dest [${ids[target - 1]} 0 R /Fit]` : `/A << /S /URI /URI ${pdfString(target)} >>`;
      return `<< /Type /Annot /Subtype /Link /Rect [${area}] /Border [0 0 0] ${action} >>`;
    });
    file.set(
      ids[i],
      `<< /Type /Page /Parent ${pages} 0 R /MediaBox [0 0 ${number(sheet.width * MM)} ${number(sheet.height * MM)}]` +
        ` /Contents ${content} 0 R /Resources << /Font << ${fonts} >> >> /Annots [${links.join(' ')}] >>`,
    );
  }
  file.set(pages, `<< /Type /Pages /Kids [${ids.map((id) => `${id} 0 R`).join(' ')}] /Count ${ids.length} >>`);
  const root = file.add(`<< /Type /Catalog /Pages ${pages} 0 R >>`);
  const pdf = file.finish(root, { title: 'UniView product brief', created: new Date(Date.UTC(2026, 0, 1)) });
  return Buffer.from(await pdf.arrayBuffer());
}

/** An address as PDF text; addresses are plain ASCII. */
const pdfString = (text) => `(${text.replace(/[\\()]/g, '\\$&')})`;
