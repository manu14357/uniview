// Generates the demo's sample files in demo/public/samples.
// The nist-*.* samples are test models by NIST (public domain) and are not generated.
// The CAD samples come from cad-engine/examples/sample_drawing.rs:
//   cd cad-engine && cargo run --release --example sample_drawing -- ../demo/public/samples
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { crc32, deflateSync } from 'node:zlib';
import { jsPDF } from 'jspdf';
import JSZip from 'jszip';
import * as XLSX from 'xlsx';
import { sampleDeck, warmUpDeck } from './sample-deck.mjs';
import { gearsGlb } from './sample-gears.mjs';

const out = join(import.meta.dirname, '..', 'demo', 'public', 'samples');
mkdirSync(out, { recursive: true });
const write = (name, data) => {
  writeFileSync(join(out, name), data);
  console.log(`  ${name}`);
};

// ---------- Data shared by several samples ----------

const regions = ['North', 'South', 'East', 'West', 'Central'];
const products = ['Sensors', 'Controllers', 'Cables', 'Enclosures', 'Software'];
const months = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
let seed = 7;
const random = () => ((seed = (seed * 16807) % 2147483647) - 1) / 2147483646;
const orders = Array.from({ length: 480 }, (_, i) => {
  const units = 5 + Math.floor(random() * 120);
  const price = Math.round((20 + random() * 480) * 100) / 100;
  return {
    id: `SO-${String(10001 + i)}`,
    date: new Date(Date.UTC(2026, Math.floor(i / 40), 1 + (i % 28))),
    region: regions[i % regions.length],
    product: products[Math.floor(random() * products.length)],
    units,
    price,
  };
});

// ---------- Spreadsheet (.xlsx) and CSV ----------

function spreadsheet() {
  const wb = XLSX.utils.book_new();
  const header = ['Order', 'Date', 'Region', 'Product', 'Units', 'Unit price', 'Total'];
  const rows = orders.map((o, i) => [o.id, o.date, o.region, o.product, o.units, o.price, { f: `E${i + 2}*F${i + 2}` }]);
  const ws = XLSX.utils.aoa_to_sheet([header, ...rows], { cellDates: true });
  for (let r = 2; r <= rows.length + 1; r++) {
    ws[`B${r}`].z = 'yyyy-mm-dd';
    ws[`F${r}`].z = '#,##0.00';
    ws[`G${r}`].z = '#,##0.00';
    ws[`G${r}`].v = orders[r - 2].units * orders[r - 2].price;
    ws[`G${r}`].t = 'n';
  }
  ws['!cols'] = [{ wch: 10 }, { wch: 12 }, { wch: 10 }, { wch: 13 }, { wch: 7 }, { wch: 11 }, { wch: 12 }];
  ws['!autofilter'] = { ref: `A1:G${rows.length + 1}` };
  XLSX.utils.book_append_sheet(wb, ws, 'Orders');

  const summary = [['Sales summary 2026'], [], ['Region', ...months, 'Year']];
  for (const region of regions) {
    const byMonth = months.map((_, m) =>
      orders
        .filter((o) => o.region === region && o.date.getUTCMonth() === m)
        .reduce((sum, o) => sum + o.units * o.price, 0),
    );
    summary.push([region, ...byMonth.map((v) => Math.round(v)), Math.round(byMonth.reduce((a, b) => a + b, 0))]);
  }
  const ss = XLSX.utils.aoa_to_sheet(summary);
  ss['!merges'] = [{ s: { r: 0, c: 0 }, e: { r: 0, c: 13 } }];
  ss['!cols'] = [{ wch: 12 }, ...months.map(() => ({ wch: 9 })), { wch: 11 }];
  for (const key of Object.keys(ss)) {
    if (!key.startsWith('!') && ss[key].t === 'n') ss[key].z = '#,##0';
  }
  XLSX.utils.book_append_sheet(wb, ss, 'Summary');

  const products2 = XLSX.utils.aoa_to_sheet([
    ['Product', 'Description', 'Datasheet'],
    ['Sensors', 'Temperature, humidity and pressure sensors', 'https://example.com/sensors'],
    ['Controllers', 'Programmable logic controllers', 'https://example.com/controllers'],
    ['Cables', 'Shielded signal and power cables', 'https://example.com/cables'],
    ['Enclosures', 'IP66 steel and polycarbonate enclosures', 'https://example.com/enclosures'],
    ['Software', 'Monitoring dashboards and licences', 'https://example.com/software'],
  ]);
  for (let r = 2; r <= 6; r++) products2[`C${r}`].l = { Target: products2[`C${r}`].v };
  products2['!cols'] = [{ wch: 13 }, { wch: 44 }, { wch: 34 }];
  XLSX.utils.book_append_sheet(wb, products2, 'Products');

  write('sales-report.xlsx', XLSX.write(wb, { type: 'buffer', bookType: 'xlsx' }));
  write(
    'orders.csv',
    [
      'order,date,region,product,units,unit_price',
      ...orders.map((o) => [o.id, o.date.toISOString().slice(0, 10), o.region, o.product, o.units, o.price.toFixed(2)].join(',')),
    ].join('\n') + '\n',
  );
}

// ---------- PDF ----------

function pdf() {
  const doc = new jsPDF({ unit: 'mm', format: 'a4' });
  doc.setProperties({ title: 'UniView product brief', author: 'UniView' });
  const page = (title, body) => {
    doc.setFillColor(37, 99, 235);
    doc.rect(0, 0, 210, 28, 'F');
    doc.setTextColor(255, 255, 255);
    doc.setFont('helvetica', 'bold');
    doc.setFontSize(20);
    doc.text(title, 18, 18);
    doc.setTextColor(30, 30, 30);
    doc.setFont('helvetica', 'normal');
    doc.setFontSize(11);
    body();
    doc.setFontSize(9);
    doc.setTextColor(120, 120, 120);
    doc.text(`Page ${doc.getNumberOfPages()}`, 190, 287, { align: 'right' });
  };
  page('UniView product brief', () => {
    doc.text(
      doc.splitTextToSize(
        'UniView shows DWG and DXF drawings, PDF, Word, spreadsheets, images, email and text files in one React component. ' +
          'This brief is a sample PDF generated for the demo. Select this text to see the text layer, or use the links below.',
        174,
      ),
      18,
      42,
    );
    doc.setFont('helvetica', 'bold');
    doc.text('Supported formats', 18, 66);
    doc.setFont('helvetica', 'normal');
    const formats = [
      ['CAD', 'DWG (R13 to 2018+), DXF'],
      ['Documents', 'PDF, DOCX, RTF'],
      ['Spreadsheets', 'XLSX, XLSM, XLSB, XLS, ODS, CSV, TSV'],
      ['Images', 'PNG, JPEG, GIF, WebP, BMP, SVG, TIFF'],
      ['Email', 'EML, Outlook MSG'],
      ['Text', 'TXT, Markdown, JSON, XML, YAML, logs, HTML'],
    ];
    formats.forEach(([k, v], i) => {
      const y = 76 + i * 9;
      doc.setFillColor(i % 2 ? 255 : 243, i % 2 ? 255 : 246, i % 2 ? 255 : 252);
      doc.rect(18, y - 6, 174, 9, 'F');
      doc.text(k, 22, y);
      doc.text(v, 70, y);
    });
    doc.setTextColor(37, 99, 235);
    doc.textWithLink('Project on GitHub', 18, 140, { url: 'https://github.com/manu14357/uniview' });
    doc.textWithLink('Jump to page 3', 80, 140, { pageNumber: 3 });
    // A simple bar chart.
    doc.setTextColor(30, 30, 30);
    doc.setFont('helvetica', 'bold');
    doc.text('Load time by format (ms, lower is better)', 18, 160);
    doc.setFont('helvetica', 'normal');
    const bars = [
      ['DWG 26 MB', 357],
      ['DXF 4 MB', 120],
      ['PDF 40 pages', 90],
      ['XLSX 20k rows', 210],
    ];
    bars.forEach(([label, ms], i) => {
      const y = 170 + i * 12;
      doc.text(label, 18, y + 5);
      doc.setFillColor(96, 165, 250);
      doc.rect(60, y, (ms / 400) * 120, 7, 'F');
      doc.text(String(ms), 62 + (ms / 400) * 120, y + 5);
    });
  });
  doc.addPage('a4', 'landscape');
  doc.setFillColor(37, 99, 235);
  doc.rect(0, 0, 297, 28, 'F');
  doc.setTextColor(255, 255, 255);
  doc.setFont('helvetica', 'bold');
  doc.setFontSize(20);
  doc.text('A landscape page', 18, 18);
  doc.setTextColor(30, 30, 30);
  doc.setFont('helvetica', 'normal');
  doc.setFontSize(11);
  doc.text('Pages can differ in size and orientation; the viewer lays each one out at its own size.', 18, 44);
  for (let i = 0; i < 12; i++) {
    doc.setDrawColor(37, 99, 235);
    doc.circle(40 + i * 20, 110, 6 + i, 'S');
  }
  doc.setFontSize(9);
  doc.setTextColor(120, 120, 120);
  doc.text('Page 2', 280, 200, { align: 'right' });
  for (let p = 3; p <= 8; p++) {
    doc.addPage('a4', 'portrait');
    page(`Section ${p - 1}`, () => {
      const paragraph =
        'Lorem ipsum dolor sit amet, consectetur adipiscing elit. Integer posuere erat a ante venenatis dapibus. ' +
        'Maecenas faucibus mollis interdum. Cras justo odio, dapibus ac facilisis in, egestas eget quam. ';
      let y = 42;
      for (let k = 0; k < 9; k++) {
        const lines = doc.splitTextToSize(paragraph.repeat(2), 174);
        doc.text(lines, 18, y);
        y += lines.length * 5 + 6;
      }
    });
  }
  write('product-brief.pdf', Buffer.from(doc.output('arraybuffer')));
}

// ---------- Word (.docx) ----------

async function docx() {
  const esc = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;');
  const p = (text, style) =>
    `<w:p>${style ? `<w:pPr><w:pStyle w:val="${style}"/></w:pPr>` : ''}<w:r><w:t xml:space="preserve">${esc(text)}</w:t></w:r></w:p>`;
  const cell = (text, shade) =>
    `<w:tc><w:tcPr><w:tcW w:w="2400" w:type="dxa"/>${shade ? '<w:shd w:val="clear" w:color="auto" w:fill="DBEAFE"/>' : ''}</w:tcPr>${p(text)}</w:tc>`;
  const table =
    '<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="0" w:type="auto"/><w:tblBorders>' +
    ['top', 'left', 'bottom', 'right', 'insideH', 'insideV'].map((b) => `<w:${b} w:val="single" w:sz="4" w:color="94A3B8"/>`).join('') +
    '</w:tblBorders></w:tblPr>' +
    [
      ['Milestone', 'Owner', 'Due', 'Status'],
      ['Site survey', 'Field team', '12 Jan', 'Done'],
      ['Design review', 'Engineering', '02 Feb', 'Done'],
      ['Procurement', 'Purchasing', '20 Feb', 'In progress'],
      ['Installation', 'Contractor', '15 Mar', 'Planned'],
    ]
      .map((row, i) => `<w:tr>${row.map((c) => cell(c, i === 0)).join('')}</w:tr>`)
      .join('') +
    '</w:tbl>';
  const body = [
    p('Project kickoff notes', 'Title'),
    p('This Word document is a sample for the UniView demo. It has headings, paragraphs, a list and a table.'),
    p('Goals', 'Heading1'),
    ...['Replace the ageing control panels in buildings A and B.', 'Cut energy use for ventilation by 20 %.', 'Give the facilities team one dashboard for all sites.'].map(
      (t) => `<w:p><w:pPr><w:pStyle w:val="ListParagraph"/><w:ind w:left="720" w:hanging="360"/></w:pPr><w:r><w:t xml:space="preserve">•  ${esc(t)}</w:t></w:r></w:p>`,
    ),
    p('Schedule', 'Heading1'),
    table,
    p(''),
    p('Risks', 'Heading1'),
    p(
      'Lead times for controllers are long. We will order the first batch before the design review closes, and keep the second batch flexible until the survey results are in.',
    ),
    '<w:p><w:r><w:br w:type="page"/></w:r></w:p>',
    p('Appendix', 'Heading1'),
    ...Array.from({ length: 12 }, (_, i) =>
      p(`Note ${i + 1}. Sed posuere consectetur est at lobortis. Aenean lacinia bibendum nulla sed consectetur. Donec ullamcorper nulla non metus auctor fringilla.`),
    ),
  ].join('');
  const zip = new JSZip();
  zip.file(
    '[Content_Types].xml',
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>',
  );
  zip.file(
    '_rels/.rels',
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>',
  );
  zip.file(
    'word/_rels/document.xml.rels',
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>',
  );
  const style = (id, name, run, para = '') =>
    `<w:style w:type="paragraph" w:styleId="${id}"><w:name w:val="${name}"/><w:basedOn w:val="Normal"/><w:pPr>${para}</w:pPr><w:rPr>${run}</w:rPr></w:style>`;
  zip.file(
    'word/styles.xml',
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">' +
      '<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri"/><w:sz w:val="22"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>' +
      '<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>' +
      style('Title', 'Title', '<w:b/><w:color w:val="1E3A8A"/><w:sz w:val="48"/>', '<w:spacing w:after="240"/>') +
      style('Heading1', 'heading 1', '<w:b/><w:color w:val="2563EB"/><w:sz w:val="30"/>', '<w:spacing w:before="240" w:after="120"/>') +
      style('ListParagraph', 'List Paragraph', '') +
      '<w:style w:type="table" w:styleId="TableGrid"><w:name w:val="Table Grid"/></w:style></w:styles>',
  );
  zip.file(
    'word/document.xml',
    `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>${body}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:document>`,
  );
  write('kickoff-notes.docx', await zip.generateAsync({ type: 'nodebuffer', compression: 'DEFLATE' }));
}

// ---------- Presentation (.pptx) ----------

async function presentation() {
  // A control panel at dusk: a soft sky, and rows of lamps.
  const photo = png(570, 380, (x, y) => {
    const lamp = Math.hypot((x % 57) - 28, (y % 54) - 27);
    const lit = y > 108 && y < 324 && lamp < 9;
    const on = (Math.floor(x / 57) * 7 + Math.floor(y / 54) * 3) % 5 > 0;
    if (lit) return on ? [52, 211, 153, 255] : [248, 113, 113, 255];
    const shade = y > 90 && y < 342 ? 0.45 : 1;
    return [30 + x * 0.12, 58 + y * 0.1, 138 + (380 - y) * 0.2].map((c) => Math.round(c * shade)).concat(255);
  });
  write('project-review.pptx', await sampleDeck(photo));
  // Not a sample: the slides engine draws this one before the first file comes.
  const warmUp = (await warmUpDeck()).toString('base64');
  writeFileSync(
    join(import.meta.dirname, '../src/renderers/slides/warmUpDeck.ts'),
    `/** A small .pptx file in base64, made by scripts/make-samples.mjs. */\nexport const WARM_UP_DECK =\n  '${warmUp}';\n`,
  );
}

// ---------- Images ----------

function png(width, height, pixel) {
  const raw = Buffer.alloc((width * 4 + 1) * height);
  for (let y = 0; y < height; y++) {
    raw[y * (width * 4 + 1)] = 0;
    for (let x = 0; x < width; x++) {
      const [r, g, b, a] = pixel(x, y);
      const o = y * (width * 4 + 1) + 1 + x * 4;
      raw[o] = r;
      raw[o + 1] = g;
      raw[o + 2] = b;
      raw[o + 3] = a;
    }
  }
  const chunk = (type, data) => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length);
    const body = Buffer.concat([Buffer.from(type), data]);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(body));
    return Buffer.concat([len, body, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr.set([8, 6, 0, 0, 0], 8);
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk('IHDR', ihdr),
    chunk('IDAT', deflateSync(raw, { level: 9 })),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

function images() {
  // A colourful pattern with a transparent border, to show the checkerboard.
  write(
    'pattern.png',
    png(720, 480, (x, y) => {
      const u = x / 720;
      const v = y / 480;
      const d = Math.hypot(x - 360, y - 240);
      const ring = Math.sin(d / 18) * 0.5 + 0.5;
      const edge = Math.min(x, y, 719 - x, 479 - y);
      return [
        Math.round(40 + 180 * u * ring + 30),
        Math.round(80 + 120 * v),
        Math.round(200 - 120 * u + 50 * ring),
        edge < 24 ? Math.round((edge / 24) * 255) : 255,
      ];
    }),
  );
  write(
    'logo.svg',
    `<svg xmlns="http://www.w3.org/2000/svg" width="640" height="400" viewBox="0 0 640 400">
  <defs>
    <linearGradient id="g" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#2563eb"/>
      <stop offset="1" stop-color="#7c3aed"/>
    </linearGradient>
  </defs>
  <rect width="640" height="400" rx="28" fill="#0f172a"/>
  <g transform="translate(120 110)">
    <rect width="140" height="180" rx="16" fill="url(#g)"/>
    <path d="M100 0v40h40" fill="none" stroke="#fff" stroke-opacity=".6" stroke-width="6"/>
    <path d="M30 70h80M30 100h80M30 130h50" stroke="#fff" stroke-width="10" stroke-linecap="round"/>
  </g>
  <text x="300" y="210" font-family="Segoe UI, Helvetica, Arial, sans-serif" font-size="64" font-weight="700" fill="#f8fafc">UniView</text>
  <text x="302" y="252" font-family="Segoe UI, Helvetica, Arial, sans-serif" font-size="22" fill="#94a3b8">every file, one viewer</text>
</svg>
`,
  );
}

// ---------- Email (.eml) ----------

function email() {
  const tiny = png(120, 60, (x, y) => [37 + x, 99 + y, 235, 255]).toString('base64');
  const attachment = Buffer.from(
    'order,region,units\nSO-10001,North,42\nSO-10002,South,17\n',
  ).toString('base64');
  const html = `<html><body style="font-family:Segoe UI,Helvetica,Arial,sans-serif;color:#1f2937;max-width:640px;margin:24px auto">
<h2 style="color:#2563eb">Weekly site report</h2>
<p>Hi team,</p>
<p>Installation at <b>Building A</b> is on schedule. The new controllers are online and the dashboard is live.</p>
<p><img src="cid:chart@uniview" alt="Progress chart" width="240" height="120"></p>
<table style="border-collapse:collapse">
<tr><th style="border:1px solid #cbd5e1;padding:4px 8px">Site</th><th style="border:1px solid #cbd5e1;padding:4px 8px">Progress</th></tr>
<tr><td style="border:1px solid #cbd5e1;padding:4px 8px">Building A</td><td style="border:1px solid #cbd5e1;padding:4px 8px">85 %</td></tr>
<tr><td style="border:1px solid #cbd5e1;padding:4px 8px">Building B</td><td style="border:1px solid #cbd5e1;padding:4px 8px">40 %</td></tr>
</table>
<p>The order list is attached. More at <a href="https://github.com/manu14357/uniview">the project page</a>.</p>
<p>Regards,<br>Field team</p>
<script>alert('scripts never run in the viewer')</script>
</body></html>`;
  const text = 'Hi team,\n\nInstallation at Building A is on schedule.\n\nRegards,\nField team\n';
  const wrap = (s) => s.match(/.{1,76}/g).join('\r\n');
  const eml = [
    'From: Field Team <field.team@example.com>',
    'To: Project Office <office@example.com>',
    'Cc: Engineering <engineering@example.com>',
    'Subject: Weekly site report',
    'Date: Fri, 11 Dec 2026 16:30:00 +0000',
    'Message-ID: <sample-report@example.com>',
    'MIME-Version: 1.0',
    'Content-Type: multipart/mixed; boundary="mixed"',
    '',
    '--mixed',
    'Content-Type: multipart/related; boundary="related"',
    '',
    '--related',
    'Content-Type: multipart/alternative; boundary="alt"',
    '',
    '--alt',
    'Content-Type: text/plain; charset=utf-8',
    'Content-Transfer-Encoding: 8bit',
    '',
    text,
    '--alt',
    'Content-Type: text/html; charset=utf-8',
    'Content-Transfer-Encoding: base64',
    '',
    wrap(Buffer.from(html).toString('base64')),
    '--alt--',
    '',
    '--related',
    'Content-Type: image/png',
    'Content-Transfer-Encoding: base64',
    'Content-ID: <chart@uniview>',
    'Content-Disposition: inline; filename="chart.png"',
    '',
    wrap(tiny),
    '--related--',
    '',
    '--mixed',
    'Content-Type: text/csv; name="orders.csv"',
    'Content-Transfer-Encoding: base64',
    'Content-Disposition: attachment; filename="orders.csv"',
    '',
    wrap(attachment),
    '--mixed--',
    '',
  ].join('\r\n');
  write('site-report.eml', eml);
}

// ---------- Text formats ----------

function texts() {
  write(
    'orders.json',
    JSON.stringify({
      generated: '2026-12-11T16:30:00Z',
      currency: 'EUR',
      orders: orders.slice(0, 60).map((o) => ({ ...o, date: o.date.toISOString().slice(0, 10) })),
    }),
  );
  write(
    'README.md',
    `# Sample Markdown

UniView shows text files with line numbers, search (**Ctrl + F**) and line wrapping.

## Features

- Opens files of any size: only the lines on screen are drawn.
- Detects UTF-8, UTF-16 and Windows-1252 text.
- Pretty-prints JSON, with a switch back to the raw file.

\`\`\`ts
import { UniView } from 'univiewer';
import 'univiewer/style.css';

<UniView file={file} theme="auto" />
\`\`\`
`,
  );
  const levels = ['INFO', 'INFO', 'INFO', 'DEBUG', 'WARN', 'ERROR'];
  const lines = [];
  let t = Date.UTC(2026, 11, 11, 8, 0, 0);
  for (let i = 0; i < 6000; i++) {
    t += Math.floor(random() * 4000);
    const level = levels[Math.floor(random() * levels.length)];
    const site = regions[i % regions.length];
    lines.push(
      `${new Date(t).toISOString()} ${level.padEnd(5)} [controller-${(i % 12) + 1}] ${site}: ` +
        (level === 'ERROR'
          ? `sensor ${100 + (i % 40)} timed out after 5000 ms`
          : level === 'WARN'
            ? `temperature ${(18 + random() * 12).toFixed(1)} C above set point`
            : `cycle ${i} completed in ${Math.floor(random() * 900)} ms`),
    );
  }
  write('controller.log', lines.join('\n') + '\n');
}

console.log(`Writing samples to ${out}`);
write('gears.glb', gearsGlb());
spreadsheet();
pdf();
await docx();
await presentation();
images();
email();
texts();
