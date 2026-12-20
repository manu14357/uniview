#!/usr/bin/env node
/**
 * Make src/renderers/word/warmUpFile.ts: the document that the Word engine
 * shows before the first real one comes, so that the browser has optimised the
 * engine by then. It is built like the files of Word: many styles, a theme,
 * numbering, notes, compressed parts, and the marks that Word leaves in a text.
 *
 *   node scripts/make-warm-up-docx.mjs
 */
import { writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import JSZip from 'jszip';

const OFFICE = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
const PACKAGE = 'http://schemas.openxmlformats.org/package/2006';
const NS = [
  'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"',
  `xmlns:r="${OFFICE}"`,
  'xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"',
  'xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"',
  'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"',
  'xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"',
  'xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"',
  'xmlns:v="urn:schemas-microsoft-com:vml"',
].join(' ');
const part = (root, content, more = '') => `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\r\n<w:${root} ${NS}${more}>${content}</w:${root}>`;
const many = (count, make) => Array.from({ length: count }, (_, i) => make(i)).join('');

// ---------- Text ----------

const SENTENCE = 'The quick brown fox jumps over the lazy dog, and the dog does not mind at all. ';
const run = (text, looks = '') => `<w:r w:rsidRPr="00A77B3E">${looks && `<w:rPr>${looks}</w:rPr>`}<w:t xml:space="preserve">${text}</w:t></w:r>`;
const paragraph = (content, looks = '') => `<w:p w:rsidR="00A77B3E" w:rsidRDefault="00A77B3E">${looks && `<w:pPr>${looks}</w:pPr>`}${content}</w:p>`;
const field = (code, shown) =>
  `<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> ${code} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>${run(shown, '<w:noProof/>')}<w:r><w:fldChar w:fldCharType="end"/></w:r>`;
const text = (i) =>
  paragraph(
    [
      `<w:bookmarkStart w:id="${i}" w:name="_Ref${i}"/>`,
      run(SENTENCE),
      '<w:proofErr w:type="spellStart"/>',
      run('Words ', '<w:b/><w:bCs/><w:color w:val="1F4E79" w:themeColor="accent1"/>'),
      '<w:proofErr w:type="spellEnd"/>',
      run('in italics, ', '<w:i/><w:sz w:val="20"/><w:lang w:val="en-US"/>'),
      run('underlined', '<w:u w:val="single"/><w:rFonts w:asciiTheme="majorHAnsi" w:hAnsiTheme="majorHAnsi"/>'),
      `<w:r><w:rPr><w:rStyle w:val="Char3"/></w:rPr><w:footnoteReference w:id="2"/></w:r>`,
      run(SENTENCE, '<w:rFonts w:ascii="Times New Roman" w:hAnsi="Times New Roman" w:cs="Times New Roman"/>'),
      `<w:hyperlink r:id="rId9">${run('a link', '<w:rStyle w:val="Char1"/>')}</w:hyperlink>`,
      `<w:bookmarkEnd w:id="${i}"/>`,
      run(SENTENCE),
    ].join(''),
    ['<w:jc w:val="both"/>', '<w:spacing w:before="120" w:after="60" w:line="276" w:lineRule="auto"/>', '<w:keepNext/><w:ind w:left="360" w:right="240"/>', ''][i % 4],
  );
const heading = (i) => paragraph(run(`Heading ${i}`), `<w:pStyle w:val="Style${i % 9}"/><w:outlineLvl w:val="${i % 3}"/>`);
const item = (i) => paragraph(run(SENTENCE), `<w:pStyle w:val="Style12"/><w:numPr><w:ilvl w:val="${i % 3}"/><w:numId w:val="${1 + (i % 2)}"/></w:numPr>`);
const contents = (i) =>
  paragraph(`${run(`Chapter ${i}`)}<w:r><w:tab/></w:r>${field(`PAGEREF _Ref${i} \\h`, String(i))}`, '<w:tabs><w:tab w:val="right" w:leader="dot" w:pos="9016"/></w:tabs>');

// ---------- A table, pictures and shapes ----------

const cell = (content, looks = '') => `<w:tc><w:tcPr><w:tcW w:w="2254" w:type="dxa"/>${looks}</w:tcPr>${content}</w:tc>`;
const row = (i) =>
  `<w:tr w:rsidR="00A77B3E"><w:trPr><w:cantSplit/></w:trPr>${[
    cell(paragraph(run(`Row ${i}`)), i % 3 ? '<w:vMerge/>' : '<w:vMerge w:val="restart"/>'),
    cell(paragraph(run(SENTENCE)), '<w:shd w:val="clear" w:color="auto" w:fill="DEEAF6"/>'),
    cell(paragraph(run('1,234.50'), '<w:jc w:val="right"/>'), '<w:vAlign w:val="center"/><w:tcBorders><w:bottom w:val="double" w:sz="6" w:color="C00000"/></w:tcBorders>'),
  ].join('')}</w:tr>`;
const table = `<w:tbl><w:tblPr><w:tblStyle w:val="Table1"/><w:tblW w:w="0" w:type="auto"/><w:tblLook w:val="04A0" w:firstRow="1" w:noVBand="1"/></w:tblPr><w:tblGrid>${'<w:gridCol w:w="2254"/>'.repeat(3)}</w:tblGrid>${many(9, row)}</w:tbl>`;

const placed = (kind, uri, graphic) =>
  `<wp:${kind} distT="0" distB="0" distL="114300" distR="114300"${kind === 'anchor' ? ' simplePos="0" relativeHeight="2" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"' : ''}>${
    kind === 'anchor'
      ? '<wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="column"><wp:posOffset>3200000</wp:posOffset></wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>90000</wp:posOffset></wp:positionV>'
      : ''
  }<wp:extent cx="1440000" cy="720000"/>${kind === 'anchor' ? '<wp:wrapSquare wrapText="bothSides"/>' : ''}<wp:docPr id="1" name="Object"/><a:graphic><a:graphicData uri="${uri}">${graphic}</a:graphicData></a:graphic></wp:${kind}>`;
const size = '<a:xfrm><a:off x="0" y="0"/><a:ext cx="1440000" cy="720000"/></a:xfrm>';
const picture = `<w:r><w:drawing>${placed(
  'inline',
  'http://schemas.openxmlformats.org/drawingml/2006/picture',
  `<pic:pic><pic:nvPicPr><pic:cNvPr id="0" name="image1.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rId8"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr>${size}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic>`,
)}</w:drawing></w:r>`;
const textBox = `<w:r><mc:AlternateContent><mc:Choice Requires="wps"><w:drawing>${placed(
  'anchor',
  'http://schemas.microsoft.com/office/word/2010/wordprocessingShape',
  `<wps:wsp><wps:cNvSpPr/><wps:spPr>${size}<a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom><a:gradFill><a:gsLst><a:gs pos="0"><a:schemeClr val="accent1"/></a:gs><a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs></a:gsLst><a:lin ang="5400000"/></a:gradFill><a:ln w="12700"><a:solidFill><a:srgbClr val="1F4E79"/></a:solidFill></a:ln></wps:spPr><wps:txbx><w:txbxContent>${paragraph(run(SENTENCE))}</w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp>`,
)}</w:drawing></mc:Choice><mc:Fallback><w:pict><v:shape style="width:113pt;height:57pt"/></w:pict></mc:Fallback></mc:AlternateContent></w:r>`;

// ---------- The other parts ----------

const borders = ['top', 'left', 'bottom', 'right', 'insideH', 'insideV'].map((edge) => `<w:${edge} w:val="single" w:sz="4" w:space="0" w:color="auto"/>`).join('');
const styles = part(
  'styles',
  `<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:asciiTheme="minorHAnsi" w:eastAsiaTheme="minorEastAsia" w:hAnsiTheme="minorHAnsi" w:cstheme="minorBidi"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="en-GB" w:eastAsia="en-US" w:bidi="ar-SA"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="259" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>` +
    `<w:latentStyles w:defLockedState="0" w:defUIPriority="99" w:count="267">${many(150, (i) => `<w:lsdException w:name="Latent style ${i}" w:semiHidden="0" w:uiPriority="${i}" w:unhideWhenUsed="0"/>`)}</w:latentStyles>` +
    '<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>' +
    many(60, (i) => `<w:style w:type="paragraph" w:styleId="Style${i}"><w:name w:val="Style ${i}"/><w:basedOn w:val="${i ? `Style${i >> 1}` : 'Normal'}"/><w:next w:val="Normal"/><w:link w:val="Char${i}"/><w:uiPriority w:val="${i}"/><w:rsid w:val="00A77B3E"/><w:pPr><w:keepLines/><w:spacing w:before="${i * 4}" w:after="80"/></w:pPr><w:rPr><w:b/><w:color w:val="2E74B5" w:themeColor="accent1" w:themeShade="BF"/><w:sz w:val="${22 + (i % 8)}"/></w:rPr></w:style>`) +
    many(60, (i) => `<w:style w:type="character" w:customStyle="1" w:styleId="Char${i}"><w:name w:val="Char ${i}"/><w:basedOn w:val="Char${i + 1}"/><w:rPr>${i === 3 ? '<w:vertAlign w:val="superscript"/>' : `<w:color w:val="0563C${i % 10}"/>`}</w:rPr></w:style>`) +
    `<w:style w:type="table" w:styleId="Table1"><w:name w:val="Table Grid"/><w:pPr><w:spacing w:after="0"/></w:pPr><w:tblPr><w:tblBorders>${borders}</w:tblBorders><w:tblCellMar><w:left w:w="108" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr><w:tblStylePr w:type="firstRow"><w:rPr><w:b/></w:rPr><w:tcPr><w:shd w:val="clear" w:fill="BDD6EE"/></w:tcPr></w:tblStylePr></w:style>`,
);
const numbering = part(
  'numbering',
  many(6, (n) => `<w:abstractNum w:abstractNumId="${n}"><w:multiLevelType w:val="hybridMultilevel"/>${many(9, (i) => `<w:lvl w:ilvl="${i}" w:tplc="04090001"><w:start w:val="1"/><w:numFmt w:val="${n % 2 ? 'bullet' : ['decimal', 'lowerLetter', 'lowerRoman'][i % 3]}"/><w:lvlText w:val="${n % 2 ? '\u2022' : `%${i + 1}.`}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="${720 * (i + 1)}" w:hanging="360"/></w:pPr></w:lvl>`)}</w:abstractNum>`) +
    many(6, (n) => `<w:num w:numId="${n + 1}"><w:abstractNumId w:val="${n}"/></w:num>`),
);
const notes = part('footnotes', many(6, (i) => `<w:footnote w:id="${i}">${paragraph(run(SENTENCE), '<w:pStyle w:val="Style20"/>')}</w:footnote>`));
const colors = ['dk1 000000', 'lt1 FFFFFF', 'dk2 44546A', 'lt2 E7E6E6', 'accent1 5B9BD5', 'accent2 ED7D31', 'accent3 A5A5A5', 'accent4 FFC000', 'accent5 4472C4', 'accent6 70AD47', 'hlink 0563C1', 'folHlink 954F72'];
const theme = `<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Office"><a:themeElements><a:clrScheme name="Office">${colors.map((c) => c.split(' ')).map(([name, value]) => `<a:${name}><a:srgbClr val="${value}"/></a:${name}>`).join('')}</a:clrScheme><a:fontScheme name="Office">${['major', 'minor'].map((kind) => `<a:${kind}Font><a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/>${many(20, (i) => `<a:font script="S${i}" typeface="Arial"/>`)}</a:${kind}Font>`).join('')}</a:fontScheme></a:themeElements></a:theme>`;
const body = [
  many(5, contents),
  heading(1),
  many(5, text),
  paragraph(textBox + run(SENTENCE)),
  many(6, item),
  paragraph(picture, '<w:jc w:val="center"/>'),
  table,
  heading(2),
  many(7, (i) => text(i + 5)),
  '<w:sdt><w:sdtPr><w:id w:val="1"/></w:sdtPr><w:sdtContent>',
  many(3, item),
  '</w:sdtContent></w:sdt>',
  '<w:sectPr w:rsidR="00A77B3E"><w:headerReference w:type="default" r:id="rId3"/><w:footerReference w:type="default" r:id="rId4"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/><w:cols w:space="708"/></w:sectPr>',
].join('');

/** One red pixel. */
const PIXEL = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==';
const relationships = (list) =>
  `<Relationships xmlns="${PACKAGE}/relationships">${list.map(([id, type, target, more = '']) => `<Relationship Id="rId${id}" Type="${OFFICE}/${type}" Target="${target}"${more}/>`).join('')}</Relationships>`;
const kind = (name) => `application/vnd.openxmlformats-officedocument.wordprocessingml.${name}+xml`;
const zip = new JSZip();
const files = {
  '[Content_Types].xml': `<Types xmlns="${PACKAGE}/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/word/document.xml" ContentType="${kind('document.main')}"/><Override PartName="/word/styles.xml" ContentType="${kind('styles')}"/></Types>`,
  '_rels/.rels': relationships([[1, 'officeDocument', 'word/document.xml']]),
  'word/_rels/document.xml.rels': relationships([
    [1, 'styles', 'styles.xml'],
    [2, 'numbering', 'numbering.xml'],
    [3, 'header', 'header1.xml'],
    [4, 'footer', 'footer1.xml'],
    [5, 'footnotes', 'footnotes.xml'],
    [6, 'theme', 'theme/theme1.xml'],
    [7, 'settings', 'settings.xml'],
    [8, 'image', 'media/image1.png'],
    [9, 'hyperlink', 'https://example.com/', ' TargetMode="External"'],
  ]),
  'word/document.xml': part('document', `<w:body>${body}</w:body>`, ' mc:Ignorable=""'),
  'word/styles.xml': styles,
  'word/numbering.xml': numbering,
  'word/footnotes.xml': notes,
  'word/header1.xml': part('hdr', paragraph(run('Header'), '<w:pBdr><w:bottom w:val="single" w:sz="6" w:space="1" w:color="auto"/></w:pBdr>')),
  'word/footer1.xml': part('ftr', paragraph(`${run('Page ')}${field('PAGE', '1')}${run(' of ')}${field('NUMPAGES', '3')}`, '<w:jc w:val="center"/>')),
  'word/settings.xml': part('settings', '<w:zoom w:percent="100"/><w:defaultTabStop w:val="720"/><w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"/></w:compat>'),
  'word/theme/theme1.xml': theme,
};
// The same date every time, so that the same file comes out.
const options = { date: new Date(Date.UTC(1980, 0, 1)) };
for (const [name, content] of Object.entries(files)) zip.file(name, content, options);
zip.file('word/media/image1.png', PIXEL, { ...options, base64: true });
const bytes = await zip.generateAsync({ type: 'nodebuffer', compression: 'DEFLATE', compressionOptions: { level: 9 } });
const out = resolve(dirname(fileURLToPath(import.meta.url)), '../src/renderers/word/warmUpFile.ts');
writeFileSync(out, `/** A .docx file in base64, made by scripts/make-warm-up-docx.mjs. */\nexport const WARM_UP_FILE =\n  '${bytes.toString('base64')}';\n`);
console.log(`${out}: ${bytes.length} bytes`);
if (process.argv[2]) writeFileSync(process.argv[2], bytes);
