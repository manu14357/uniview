// Writes PowerPoint files: the sample of the demo, and the small one that the
// slides engine draws to warm up.
import JSZip from 'jszip';

const XML = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>';
const NS =
  'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"';
const REL = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
const TYPE = 'application/vnd.openxmlformats-officedocument';

const esc = (text) => String(text).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/"/g, '&quot;');
const emu = (inches) => Math.round(inches * 914400);
const WIDTH = 13.333;
const HEIGHT = 7.5;

// ---------- Parts of a slide. Places and sizes are in inches. ----------

let nextId = 2;
const name = (kind) => `<p:cNvPr id="${nextId}" name="${kind} ${nextId++ - 1}"/>`;
const xfrm = ([x, y, w, h], tag = 'a', more = '') =>
  `<${tag}:xfrm${more}><a:off x="${emu(x)}" y="${emu(y)}"/><a:ext cx="${emu(w)}" cy="${emu(h)}"/></${tag}:xfrm>`;
const color = (value, inside = '') =>
  /^[0-9A-F]{6}$/.test(value) ? `<a:srgbClr val="${value}">${inside}</a:srgbClr>` : `<a:schemeClr val="${value}">${inside}</a:schemeClr>`;
const solid = (value, inside) => `<a:solidFill>${color(value, inside)}</a:solidFill>`;
const gradient = (from, to, angle) =>
  `<a:gradFill><a:gsLst><a:gs pos="0">${color(from)}</a:gs><a:gs pos="100000">${color(to)}</a:gs></a:gsLst><a:lin ang="${angle * 60000}" scaled="0"/></a:gradFill>`;

/** `**bold**` and `[text](rId)` are understood. */
function runs(text, props = '', inside = '') {
  return text
    .split(/(\*\*.+?\*\*|\[.+?\]\(.+?\))/)
    .filter(Boolean)
    .map((part) => {
      const link = /^\[(.+)\]\((.+)\)$/.exec(part);
      const bold = part.startsWith('**');
      const fill = link ? `<a:hlinkClick r:id="${link[2]}"/>` : '';
      return `<a:r><a:rPr lang="en-US"${props}${bold ? ' b="1"' : ''}>${inside}${fill}</a:rPr><a:t>${esc(link ? link[1] : bold ? part.slice(2, -2) : part)}</a:t></a:r>`;
    })
    .join('');
}
const para = (text, { level = 0, align, size, fill } = {}) =>
  `<a:p><a:pPr${level ? ` lvl="${level}"` : ''}${align ? ` algn="${align}"` : ''}/>${runs(text, size ? ` sz="${size * 100}"` : '', fill ? solid(fill) : '')}</a:p>`;

const placeholder = (type, paragraphs, idx) =>
  `<p:sp><p:nvSpPr>${name('Placeholder')}<p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph${type ? ` type="${type}"` : ''}${idx ? ` idx="${idx}"` : ''}/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>${paragraphs}</p:txBody></p:sp>`;

function shape(preset, place, { fill, line, text = '', effects = '', turn = 0 } = {}) {
  const looks = `${fill ?? '<a:noFill/>'}${line ?? '<a:ln><a:noFill/></a:ln>'}${effects}`;
  const turned = turn ? ` rot="${turn * 60000}"` : '';
  return `<p:sp><p:nvSpPr>${name('Shape')}<p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>${xfrm(place, 'a', turned)}<a:prstGeom prst="${preset}"><a:avLst/></a:prstGeom>${looks}</p:spPr><p:txBody><a:bodyPr wrap="square" anchor="ctr"><a:normAutofit/></a:bodyPr><a:lstStyle/>${text || '<a:p/>'}</p:txBody></p:sp>`;
}
const SHADOW = `<a:effectLst><a:outerShdw blurRad="152400" dist="50800" dir="5400000" algn="t" rotWithShape="0">${color('000000', '<a:alpha val="28000"/>')}</a:outerShdw></a:effectLst>`;

const connector = ([x1, y1, x2, y2], fill) =>
  `<p:cxnSp><p:nvCxnSpPr>${name('Connector')}<p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr>${xfrm([x1, y1, x2 - x1, y2 - y1])}<a:prstGeom prst="straightConnector1"><a:avLst/></a:prstGeom><a:ln w="28575">${solid(fill)}<a:tailEnd type="triangle"/></a:ln></p:spPr></p:cxnSp>`;

const picture = (id, place, geometry) =>
  `<p:pic><p:nvPicPr>${name('Picture')}<p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="${id}"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>${xfrm(place)}<a:prstGeom prst="${geometry}"><a:avLst/></a:prstGeom></p:spPr></p:pic>`;

const frame = (place, uri, content) =>
  `<p:graphicFrame><p:nvGraphicFramePr>${name('Frame')}<p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>${xfrm(place, 'p')}<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/${uri}">${content}</a:graphicData></a:graphic></p:graphicFrame>`;
const chartFrame = (id, place) =>
  frame(place, 'chart', `<c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="${id}"/>`);

/** Rows of texts; the first row is the head. Style "Medium Style 2 - Accent 1". */
function table([x, y, w, rowHeight], rows, widths) {
  const total = widths.reduce((sum, width) => sum + width, 0);
  const grid = widths.map((width) => `<a:gridCol w="${emu((w * width) / total)}"/>`).join('');
  const cell = (text, i) =>
    `<a:tc><a:txBody><a:bodyPr/><a:lstStyle/>${para(text, { size: 16, align: i > 1 ? 'r' : undefined })}</a:txBody><a:tcPr anchor="ctr"/></a:tc>`;
  const body = rows.map((row) => `<a:tr h="${emu(rowHeight)}">${row.map(cell).join('')}</a:tr>`).join('');
  return frame(
    [x, y, w, rowHeight * rows.length],
    'table',
    `<a:tbl><a:tblPr firstRow="1" bandRow="1"><a:tableStyleId>{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}</a:tableStyleId></a:tblPr><a:tblGrid>${grid}</a:tblGrid>${body}</a:tbl>`,
  );
}

// ---------- Charts ----------

const points = (values) => values.map((value, i) => `<c:pt idx="${i}"><c:v>${esc(value)}</c:v></c:pt>`).join('');
const strings = (values) =>
  `<c:strRef><c:f>Sheet1!A1</c:f><c:strCache><c:ptCount val="${values.length}"/>${points(values)}</c:strCache></c:strRef>`;
const numbers = (values, code) =>
  `<c:numRef><c:f>Sheet1!B1</c:f><c:numCache><c:formatCode>${esc(code)}</c:formatCode><c:ptCount val="${values.length}"/>${points(values)}</c:numCache></c:numRef>`;
const series = (i, title, names, values, code, more = '') =>
  `<c:ser><c:idx val="${i}"/><c:order val="${i}"/><c:tx>${strings([title])}</c:tx>${more}<c:cat>${strings(names)}</c:cat><c:val>${numbers(values, code)}</c:val></c:ser>`;
const chartText = (size) =>
  `<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="${size * 100}">${solid('tx1', '<a:lumMod val="65000"/><a:lumOff val="35000"/>')}</a:defRPr></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>`;
const chartPart = (plots, legend) =>
  `${XML}<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" ${NS}><c:roundedCorners val="0"/><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:layout/>${plots}</c:plotArea><c:legend><c:legendPos val="${legend}"/><c:overlay val="0"/></c:legend><c:plotVisOnly val="1"/><c:dispBlanksAs val="gap"/></c:chart><c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr>${chartText(14)}</c:chartSpace>`;
const GRID = `<c:majorGridlines><c:spPr><a:ln w="9525">${solid('tx1', '<a:lumMod val="15000"/><a:lumOff val="85000"/>')}</a:ln></c:spPr></c:majorGridlines>`;
const axes = (code) =>
  `<c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="2"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/>${GRID}<c:numFmt formatCode="${esc(code)}" sourceLinked="0"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:spPr><a:ln><a:noFill/></a:ln></c:spPr><c:crossAx val="1"/></c:valAx>`;
const LINE_LOOKS = `<c:spPr><a:ln w="34925" cap="rnd">${solid('accent4')}<a:round/></a:ln></c:spPr><c:marker><c:symbol val="circle"/><c:size val="8"/><c:spPr>${solid('accent4')}</c:spPr></c:marker>`;
const columnsAndLine = (names, columns, line, code) =>
  chartPart(
    `<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:varyColors val="0"/>${columns.map(([title, values], i) => series(i, title, names, values, code)).join('')}<c:gapWidth val="80"/><c:overlap val="-10"/><c:axId val="1"/><c:axId val="2"/></c:barChart>` +
      `<c:lineChart><c:grouping val="standard"/><c:varyColors val="0"/>${series(columns.length, line[0], names, line[1], code, LINE_LOOKS)}<c:axId val="1"/><c:axId val="2"/></c:lineChart>${axes(code)}`,
    'b',
  );
const PERCENTS = `<c:dLbls><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1400" b="1">${solid('bg1')}</a:defRPr></a:pPr></a:p></c:txPr><c:showLegendKey val="0"/><c:showVal val="0"/><c:showCatName val="0"/><c:showSerName val="0"/><c:showPercent val="1"/><c:showBubbleSize val="0"/></c:dLbls>`;
const ring = (title, names, values) =>
  chartPart(
    `<c:doughnutChart><c:varyColors val="1"/>${series(0, title, names, values, '0%', PERCENTS)}<c:firstSliceAng val="0"/><c:holeSize val="58"/></c:doughnutChart>`,
    'r',
  );

// ---------- Theme, master and layouts ----------

const COLORS = {
  dk1: '0F172A',
  lt1: 'FFFFFF',
  dk2: '1E3A8A',
  lt2: 'F1F5F9',
  accent1: '2563EB',
  accent2: '7C3AED',
  accent3: '0D9488',
  accent4: 'F59E0B',
  accent5: 'DC2626',
  accent6: '64748B',
  hlink: '2563EB',
  folHlink: '7C3AED',
};
const fonts = (tag, latin) => `<a:${tag}><a:latin typeface="${latin}"/><a:ea typeface=""/><a:cs typeface=""/></a:${tag}>`;
const OWN_COLOR = '<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>';
const THEME = `${XML}<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="UniView"><a:themeElements><a:clrScheme name="UniView">${Object.entries(
  COLORS,
)
  .map(([key, value]) => `<a:${key}><a:srgbClr val="${value}"/></a:${key}>`)
  .join(
    '',
  )}</a:clrScheme><a:fontScheme name="UniView">${fonts('majorFont', 'Calibri')}${fonts('minorFont', 'Calibri')}</a:fontScheme><a:fmtScheme name="UniView"><a:fillStyleLst>${OWN_COLOR.repeat(3)}</a:fillStyleLst><a:lnStyleLst>${[9525, 19050, 28575].map((w) => `<a:ln w="${w}">${OWN_COLOR}</a:ln>`).join('')}</a:lnStyleLst><a:effectStyleLst>${'<a:effectStyle><a:effectLst/></a:effectStyle>'.repeat(3)}</a:effectStyleLst><a:bgFillStyleLst>${OWN_COLOR.repeat(3)}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>`;

const tree = (shapes) =>
  `<p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>${shapes}</p:spTree>`;
const background = (fill) => (fill ? `<p:bg><p:bgPr>${fill}<a:effectLst/></p:bgPr></p:bg>` : '');
const BODY = '<a:bodyPr/><a:lstStyle/>';
/** A placeholder of a master or layout, with what slides inherit from it. */
const own = (type, idx, place, body = BODY, text = '<a:p><a:endParaRPr lang="en-US"/></a:p>') =>
  `<p:sp><p:nvSpPr>${name('Placeholder')}<p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="${type}"${idx ? ` idx="${idx}"` : ''}/></p:nvPr></p:nvSpPr><p:spPr>${place ? xfrm(place) : ''}</p:spPr><p:txBody>${body}${text}</p:txBody></p:sp>`;

const level = (i, size, char) =>
  `<a:lvl${i + 1}pPr marL="${342900 * (i + 1)}" indent="-342900" algn="l"><a:lnSpc><a:spcPct val="95000"/></a:lnSpc><a:spcBef><a:spcPts val="${i ? 500 : 1000}"/></a:spcBef><a:buClr>${color('accent1')}</a:buClr><a:buFont typeface="Arial"/><a:buChar char="${char}"/><a:defRPr sz="${size}" kern="1200">${solid('tx1')}<a:latin typeface="+mn-lt"/><a:ea typeface="+mn-ea"/><a:cs typeface="+mn-cs"/></a:defRPr></a:lvl${i + 1}pPr>`;
const NUMBER =
  '<a:p><a:fld id="{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}" type="slidenum"><a:rPr lang="en-US"/><a:t>‹#›</a:t></a:fld></a:p>';
const NUMBER_BODY = `<a:bodyPr anchor="ctr"/><a:lstStyle><a:lvl1pPr algn="r"><a:defRPr sz="1200">${solid('accent6')}</a:defRPr></a:lvl1pPr></a:lstStyle>`;
const FITTED = (anchor, style = '') => `<a:bodyPr anchor="${anchor}"><a:normAutofit/></a:bodyPr><a:lstStyle>${style}</a:lstStyle>`;
const MAP =
  'bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"';
const master = () =>
  `${XML}<p:sldMaster ${NS}><p:cSld>${background(solid('bg1'))}${tree(
    shape('rect', [0, 0, 0.22, HEIGHT], { fill: gradient('accent1', 'accent2', 90) }) +
      own('title', 0, [0.8, 0.45, 11.7, 1], FITTED('ctr')) +
      own('body', 1, [0.8, 1.6, 11.7, 4.9], FITTED('t')) +
      own('sldNum', 4, [11.5, 6.85, 1.2, 0.4], NUMBER_BODY, NUMBER),
  )}</p:cSld><p:clrMap ${MAP}/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/><p:sldLayoutId id="2147483650" r:id="rId2"/></p:sldLayoutIdLst><p:txStyles><p:titleStyle><a:lvl1pPr algn="l"><a:lnSpc><a:spcPct val="90000"/></a:lnSpc><a:buNone/><a:defRPr sz="3600" b="1" kern="1200">${solid('tx2')}<a:latin typeface="+mj-lt"/><a:ea typeface="+mj-ea"/><a:cs typeface="+mj-cs"/></a:defRPr></a:lvl1pPr></p:titleStyle><p:bodyStyle>${level(0, 2400, '•')}${level(1, 2000, '–')}${level(2, 1800, '•')}</p:bodyStyle><p:otherStyle/></p:txStyles></p:sldMaster>`;
const layout = (type, title, shapes, fill = '', attributes = '') =>
  `${XML}<p:sldLayout ${NS} type="${type}"${attributes}><p:cSld name="${title}">${background(fill)}${tree(shapes)}</p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>`;
const titleLayout = () =>
  layout(
    'title',
    'Title Slide',
    own('ctrTitle', 0, [1, 2.3, 8.6, 1.5], FITTED('b', `<a:lvl1pPr><a:defRPr sz="6000">${solid('bg1')}</a:defRPr></a:lvl1pPr>`)) +
      own(
        'subTitle',
        1,
        [1, 4, 8.6, 1.2],
        FITTED('t', `<a:lvl1pPr marL="0" indent="0"><a:buNone/><a:defRPr sz="2400">${solid('bg1', '<a:alpha val="80000"/>')}</a:defRPr></a:lvl1pPr>`),
      ),
    gradient('dk2', 'accent2', 30),
    ' showMasterSp="0"',
  );
const contentLayout = () => layout('obj', 'Title and Content', own('title') + own('body', 1) + own('sldNum', 4, null, BODY, NUMBER));

// ---------- The package ----------

const CORE = 'http://schemas.openxmlformats.org/package/2006';
const relations = (list) =>
  `${XML}<Relationships xmlns="${CORE}/relationships">${list.map(([id, type, target, mode]) => `<Relationship Id="${id}" Type="${type.startsWith('http') ? type : `${REL}/${type}`}" Target="${esc(target)}"${mode ? ` TargetMode="${mode}"` : ''}/>`).join('')}</Relationships>`;

/**
 * A file from slides: `{ layout: 1 | 2, shapes, links?, pictures?, charts?, notes? }`.
 * `links`, `pictures` (PNG) and `charts` are by relationship id.
 */
function deck(slides, title = '') {
  const zip = new JSZip();
  const types = [];
  // The same date every time keeps the file the same when nothing changed.
  const date = new Date(Date.UTC(2026, 0, 1));
  const add = (path, data) => zip.file(path, data, { date, createFolders: false });
  const part = (path, type, data) => {
    types.push(`<Override PartName="/${path}" ContentType="${type}"/>`);
    add(path, data);
  };
  let parts = 0;
  slides.forEach((slide, i) => {
    const number = i + 1;
    const list = [['rId1', 'slideLayout', `../slideLayouts/slideLayout${slide.layout}.xml`]];
    for (const [id, url] of Object.entries(slide.links ?? {})) list.push([id, 'hyperlink', url, 'External']);
    for (const [id, data] of Object.entries(slide.pictures ?? {})) {
      add(`ppt/media/image${++parts}.png`, data);
      list.push([id, 'image', `../media/image${parts}.png`]);
    }
    for (const [id, data] of Object.entries(slide.charts ?? {})) {
      part(`ppt/charts/chart${++parts}.xml`, `${TYPE}.drawingml.chart+xml`, data);
      list.push([id, 'chart', `../charts/chart${parts}.xml`]);
    }
    if (slide.notes) {
      const text = own('body', 1, null, BODY, para(slide.notes));
      part(`ppt/notesSlides/notesSlide${number}.xml`, `${TYPE}.presentationml.notesSlide+xml`, `${XML}<p:notes ${NS}><p:cSld>${tree(text)}</p:cSld></p:notes>`);
      list.push(['rIdNotes', 'notesSlide', `../notesSlides/notesSlide${number}.xml`]);
    }
    part(
      `ppt/slides/slide${number}.xml`,
      `${TYPE}.presentationml.slide+xml`,
      `${XML}<p:sld ${NS}><p:cSld>${tree(slide.shapes)}</p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>`,
    );
    add(`ppt/slides/_rels/slide${number}.xml.rels`, relations(list));
  });
  part('ppt/slideMasters/slideMaster1.xml', `${TYPE}.presentationml.slideMaster+xml`, master());
  add(
    'ppt/slideMasters/_rels/slideMaster1.xml.rels',
    relations([
      ['rId1', 'slideLayout', '../slideLayouts/slideLayout1.xml'],
      ['rId2', 'slideLayout', '../slideLayouts/slideLayout2.xml'],
      ['rId3', 'theme', '../theme/theme1.xml'],
    ]),
  );
  [titleLayout(), contentLayout()].forEach((data, i) => {
    part(`ppt/slideLayouts/slideLayout${i + 1}.xml`, `${TYPE}.presentationml.slideLayout+xml`, data);
    add(`ppt/slideLayouts/_rels/slideLayout${i + 1}.xml.rels`, relations([['rId1', 'slideMaster', '../slideMasters/slideMaster1.xml']]));
  });
  part('ppt/theme/theme1.xml', `${TYPE}.theme+xml`, THEME);
  part(
    'ppt/presentation.xml',
    `${TYPE}.presentationml.presentation.main+xml`,
    `${XML}<p:presentation ${NS}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rIdMaster"/></p:sldMasterIdLst><p:sldIdLst>${slides.map((_, i) => `<p:sldId id="${256 + i}" r:id="rId${i + 1}"/>`).join('')}</p:sldIdLst><p:sldSz cx="${emu(WIDTH)}" cy="${emu(HEIGHT)}"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>`,
  );
  add(
    'ppt/_rels/presentation.xml.rels',
    relations([
      ['rIdMaster', 'slideMaster', 'slideMasters/slideMaster1.xml'],
      ['rIdTheme', 'theme', 'theme/theme1.xml'],
      ...slides.map((_, i) => [`rId${i + 1}`, 'slide', `slides/slide${i + 1}.xml`]),
    ]),
  );
  part(
    'docProps/core.xml',
    'application/vnd.openxmlformats-package.core-properties+xml',
    `${XML}<cp:coreProperties xmlns:cp="${CORE}/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>${esc(title)}</dc:title><dc:creator>UniView</dc:creator></cp:coreProperties>`,
  );
  add(
    '_rels/.rels',
    relations([
      ['rId1', 'officeDocument', 'ppt/presentation.xml'],
      ['rId2', `${CORE}/relationships/metadata/core-properties`, 'docProps/core.xml'],
    ]),
  );
  add(
    '[Content_Types].xml',
    `${XML}<Types xmlns="${CORE}/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/>${types.join('')}</Types>`,
  );
  return zip.generateAsync({ type: 'nodebuffer', compression: 'DEFLATE', compressionOptions: { level: 9 } });
}

// ---------- The decks ----------

const QUARTERS = ['Q1', 'Q2', 'Q3', 'Q4'];
const pageNumber = () => placeholder('sldNum', NUMBER, 4);

/** The sample of the demo. `photo` is a PNG picture. */
export function sampleDeck(photo) {
  nextId = 2;
  const steps = [
    ['Survey', 'Measure every site once', 'accent1'],
    ['Design', 'One panel type for all', 'accent2'],
    ['Install', 'Two weeks per building', 'accent3'],
    ['Hand over', 'Training and dashboard', 'accent4'],
  ];
  const card = ([title, text, fill], i) =>
    shape('roundRect', [0.8 + i * 3.05, 2.2, 2.5, 2], {
      fill: solid(fill),
      effects: SHADOW,
      text: para(`**${title}**`, { align: 'ctr', size: 24, fill: 'bg1' }) + para(text, { align: 'ctr', size: 16, fill: 'bg1' }),
    }) + (i < 3 ? connector([3.35 + i * 3.05, 3.2, 3.8 + i * 3.05, 3.2], 'accent6') : '');
  return deck(
    [
      {
        layout: 1,
        shapes:
          shape('ellipse', [9.4, -1.6, 6, 6], { fill: solid('bg1', '<a:alpha val="9000"/>') }) +
          shape('ellipse', [10.6, 3.4, 4.6, 4.6], { fill: solid('bg1', '<a:alpha val="12000"/>') }) +
          shape('star5', [10.1, 1.2, 1.9, 1.9], { fill: solid('accent4'), effects: SHADOW, turn: 12 }) +
          placeholder('ctrTitle', para('Controls upgrade')) +
          placeholder('subTitle', para('Results of the first year, and what comes next'), 1),
        notes: 'Welcome everybody. Ten minutes for the results, ten for questions.',
      },
      {
        layout: 2,
        links: { rIdLink: 'https://github.com/manu14357/uniview' },
        shapes:
          placeholder('title', para('What we wanted')) +
          placeholder(
            '',
            para('Replace the ageing panels in **eight buildings**') +
              para('Same controller everywhere, so that one spare part fits all', { level: 1 }) +
              para('Wiring stays where it is', { level: 1 }) +
              para('Cut the energy for ventilation by **20 %**') +
              para('Give the facilities team one dashboard') +
              para('Alarms first, history second', { level: 1 }) +
              para('More at [the project page](rIdLink)'),
            1,
          ) +
          pageNumber(),
      },
      {
        layout: 2,
        shapes:
          placeholder('title', para('How it goes')) +
          steps.map(card).join('') +
          shape('rightArrow', [0.8, 4.9, 11.65, 1.1], {
            fill: gradient('accent1', 'accent4', 0),
            text: para('16 weeks from the first visit to the last signature', { align: 'ctr', size: 20, fill: 'bg1' }),
          }) +
          pageNumber(),
      },
      {
        layout: 2,
        charts: {
          rIdBars: columnsAndLine(
            QUARTERS,
            [
              ['Before', [412, 388, 365, 420]],
              ['After', [398, 331, 287, 304]],
            ],
            ['Target', [400, 350, 320, 320]],
            '#,##0',
          ),
          rIdRing: ring('Share', ['Ventilation', 'Heating', 'Lighting', 'Other'], [0.42, 0.31, 0.17, 0.1]),
        },
        shapes:
          placeholder('title', para('Energy, in megawatt hours')) +
          chartFrame('rIdBars', [0.8, 1.6, 7, 4.9]) +
          chartFrame('rIdRing', [8, 1.8, 4.6, 4.2]) +
          pageNumber(),
      },
      {
        layout: 2,
        pictures: { rIdPhoto: photo },
        shapes:
          placeholder('title', para('Where we are')) +
          table(
            [0.8, 1.8, 7.4, 0.62],
            [
              ['Building', 'State', 'Panels', 'Cost'],
              ['A', 'Done', '24', '€ 48,200'],
              ['B', 'Done', '18', '€ 37,900'],
              ['C', 'In progress', '31', '€ 22,400'],
              ['D', 'Planned', '27', '—'],
              ['E', 'Planned', '15', '—'],
            ],
            [2, 2.2, 1.4, 1.8],
          ) +
          picture('rIdPhoto', [8.7, 1.8, 3.8, 2.53], 'roundRect') +
          shape('wedgeRoundRectCallout', [8.9, 4.9, 3.4, 1.1], {
            fill: solid('bg2'),
            line: `<a:ln w="12700">${solid('accent1')}</a:ln>`,
            text: para('Panel C-12 was the first to run on its own', { align: 'ctr', size: 16, fill: 'tx1' }),
          }) +
          pageNumber(),
      },
    ],
    'Controls upgrade',
  );
}

/** One slide with what most slides have: the engine draws it until the browser has optimised it. */
export function warmUpDeck() {
  nextId = 2;
  const columns = [
    ['A', [4, 3, 6, 5]],
    ['B', [2, 5, 3, 4]],
  ];
  const rows = [
    ['One', 'Two', 'Three'],
    ['1', '2', '3'],
    ['4', '5', '6'],
  ];
  return deck([
    {
      layout: 2,
      charts: { rIdBars: columnsAndLine(QUARTERS, columns, ['C', [3, 4, 5, 4]], '0.0') },
      shapes:
        placeholder('title', para('The quick brown fox')) +
        placeholder(
          '',
          para('jumps over the **lazy** dog') +
            para('and back again, as often as it takes to fill a second line of this text, which is not much longer now', { level: 1 }),
          1,
        ) +
        shape('roundRect', [1, 4, 2, 1], { fill: gradient('accent1', 'accent2', 45), effects: SHADOW, text: para('Shape', { align: 'ctr' }) }) +
        connector([3, 4, 5, 6], 'accent3') +
        table([6, 4, 5, 0.5], rows, [1, 1, 1]) +
        chartFrame('rIdBars', [1, 5, 4, 2]),
    },
  ]);
}
