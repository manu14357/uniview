// Writes the demo's Excel sample: a table with data bars, and a summary with a
// colour scale, sparklines and two charts.
import JSZip from 'jszip';

const XML = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>';
const MAIN = 'http://schemas.openxmlformats.org/spreadsheetml/2006/main';
const REL = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
const RELS = 'http://schemas.openxmlformats.org/package/2006/relationships';
const TYPE = 'application/vnd.openxmlformats-officedocument';
const DRAWING = 'http://schemas.openxmlformats.org/drawingml/2006';

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
const COLORS = ['2563EB', '7C3AED', '0D9488', 'F59E0B', 'DB2777'];

const esc = (text) => String(text).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/"/g, '&quot;');
const column = (index) => String.fromCharCode(65 + index);
const serial = (date) => date.getTime() / 86_400_000 + 25_569;
const relations = (list) =>
  `${XML}<Relationships xmlns="${RELS}">${list
    .map(([id, type, target, more = '']) => `<Relationship Id="${id}" Type="${REL}/${type}" Target="${esc(target)}"${more}/>`)
    .join('')}</Relationships>`;

// ---------- Looks of cells, by their place in the list ----------

const FONTS = [
  '<sz val="11"/><color rgb="FF1F2937"/><name val="Calibri"/><family val="2"/>',
  '<b/><sz val="18"/><color rgb="FF1E3A8A"/><name val="Calibri"/><family val="2"/>',
  '<sz val="11"/><color rgb="FF6B7280"/><name val="Calibri"/><family val="2"/>',
  '<b/><sz val="11"/><color rgb="FFFFFFFF"/><name val="Calibri"/><family val="2"/>',
  '<b/><sz val="11"/><color rgb="FF1F2937"/><name val="Calibri"/><family val="2"/>',
  '<u/><sz val="11"/><color rgb="FF2563EB"/><name val="Calibri"/><family val="2"/>',
];
const FILLS = ['<patternFill patternType="none"/>', '<patternFill patternType="gray125"/>', '<patternFill patternType="solid"><fgColor rgb="FF1E3A8A"/></patternFill>'];
const BORDERS = [
  '<left/><right/><top/><bottom/><diagonal/>',
  '<left/><right/><top style="medium"><color rgb="FF1E3A8A"/></top><bottom/><diagonal/>',
];
const FORMATS = { 164: 'yyyy-mm-dd', 165: '#,##0,' };
/** name: [font, fill, border, number format, alignment] */
const LOOKS = {
  plain: [0, 0, 0, 0],
  date: [0, 0, 0, 164],
  money: [0, 0, 0, 4],
  thousands: [0, 0, 0, 165, 'center'],
  title: [1, 0, 0, 0],
  note: [2, 0, 0, 0],
  head: [3, 2, 0, 0],
  headMiddle: [3, 2, 0, 0, 'center'],
  name: [4, 0, 0, 0],
  year: [4, 0, 0, 165, 'center'],
  total: [4, 0, 1, 0],
  totalNumber: [4, 0, 1, 165, 'center'],
  link: [5, 0, 0, 0],
};
const look = (name) => Object.keys(LOOKS).indexOf(name);

const styles = () => {
  const list = (tag, inside, items) => `<${tag}s count="${items.length}">${items.map((item) => `<${inside}>${item}</${inside}>`).join('')}</${tag}s>`;
  const cells = Object.values(LOOKS).map(
    ([font, fill, border, format, align]) =>
      `<xf numFmtId="${format}" fontId="${font}" fillId="${fill}" borderId="${border}" xfId="0" applyNumberFormat="1" applyFont="1" applyFill="1" applyBorder="1"${align ? ` applyAlignment="1"><alignment horizontal="${align}"/></xf>` : '/>'}`,
  );
  const formats = Object.entries(FORMATS).map(([id, code]) => `<numFmt numFmtId="${id}" formatCode="${esc(code)}"/>`);
  return (
    `${XML}<styleSheet xmlns="${MAIN}"><numFmts count="${formats.length}">${formats.join('')}</numFmts>` +
    list('font', 'font', FONTS) +
    list('fill', 'fill', FILLS) +
    list('border', 'border', BORDERS) +
    '<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>' +
    `<cellXfs count="${cells.length}">${cells.join('')}</cellXfs>` +
    '<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>'
  );
};

// ---------- Sheets ----------

const texts = new Map();
/** `[value, look, formula?]`; nothing for an empty cell. */
const rowXml = (row, cells, height) =>
  `<row r="${row}"${height ? ` ht="${height}" customHeight="1"` : ''}>${cells
    .map((cell, i) => {
      if (!cell) return '';
      const [value, name, formula] = cell;
      const start = `<c r="${column(i)}${row}" s="${look(name)}"`;
      if (value === '') return `${start}/>`;
      if (typeof value === 'number') return `${start}>${formula ? `<f>${formula}</f>` : ''}<v>${Math.round(value * 100) / 100}</v></c>`;
      if (!texts.has(value)) texts.set(value, texts.size);
      return `${start} t="s"><v>${texts.get(value)}</v></c>`;
    })
    .join('')}</row>`;
const widths = (list) => `<cols>${list.map((width, i) => `<col min="${i + 1}" max="${i + 1}" width="${width}" customWidth="1"/>`).join('')}</cols>`;
const sheet = ({ view = '', cols, rows, after = '' }) =>
  `${XML}<worksheet xmlns="${MAIN}" xmlns:r="${REL}"><sheetViews><sheetView workbookViewId="0"${view}</sheetViews><sheetFormatPr defaultRowHeight="15"/>${widths(cols)}<sheetData>${rows.join('')}</sheetData>${after}</worksheet>`;

const ORDER_COLUMNS = ['Order', 'Date', 'Region', 'Product', 'Units', 'Unit price', 'Total'];

function ordersSheet(orders) {
  const last = orders.length + 1;
  return sheet({
    view: '><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView>',
    cols: [11, 12, 10, 14, 9, 12, 15],
    rows: [
      rowXml(1, ORDER_COLUMNS.map((text) => [text, 'head'])),
      ...orders.map((o, i) =>
        rowXml(i + 2, [
          [o.id, 'plain'],
          [serial(o.date), 'date'],
          [o.region, 'plain'],
          [o.product, 'plain'],
          [o.units, 'plain'],
          [o.price, 'money'],
          [o.units * o.price, 'money', `E${i + 2}*F${i + 2}`],
        ]),
      ),
    ],
    after:
      `<conditionalFormatting sqref="G2:G${last}"><cfRule type="dataBar" priority="1"><dataBar><cfvo type="num" val="0"/><cfvo type="max"/><color rgb="FF93C5FD"/></dataBar></cfRule></conditionalFormatting>` +
      '<tableParts count="1"><tablePart r:id="rId1"/></tableParts>',
  });
}

const table = (last) =>
  `${XML}<table xmlns="${MAIN}" id="1" name="Orders" displayName="Orders" ref="A1:G${last}" totalsRowShown="0"><autoFilter ref="A1:G${last}"/><tableColumns count="7">${ORDER_COLUMNS.map(
    (name, i) => `<tableColumn id="${i + 1}" name="${name}"/>`,
  ).join('')}</tableColumns><tableStyleInfo name="TableStyleMedium2" showFirstColumn="0" showLastColumn="0" showRowStripes="1" showColumnStripes="0"/></table>`;

const FIRST = 5; // the row of the first region

function summarySheet(regions, byMonth) {
  const last = FIRST + regions.length - 1;
  const sum = (list) => list.reduce((a, b) => a + b, 0);
  const sparkline = (row) => `<x14:sparkline><xm:f>Summary!B${row}:M${row}</xm:f><xm:sqref>O${row}</xm:sqref></x14:sparkline>`;
  return sheet({
    view: ' showGridLines="0"/>',
    cols: [12, ...MONTHS.map(() => 5.7), 8, 16],
    rows: [
      rowXml(1, [['Sales summary 2026', 'title']], 27),
      rowXml(2, [['In thousands, by the month of the order', 'note']]),
      rowXml(4, [['Region', 'head'], ...MONTHS.map((month) => [month, 'headMiddle']), ['Year', 'headMiddle'], ['Trend', 'headMiddle']], 19),
      ...regions.map((region, i) => {
        const row = FIRST + i;
        return rowXml(
          row,
          [[region, 'name'], ...byMonth[i].map((value) => [value, 'thousands']), [sum(byMonth[i]), 'year', `SUM(B${row}:M${row})`]],
          19,
        );
      }),
      rowXml(
        last + 1,
        [
          ['Total', 'total'],
          ...MONTHS.map((_, m) => [sum(byMonth.map((list) => list[m])), 'totalNumber', `SUM(${column(m + 1)}${FIRST}:${column(m + 1)}${last})`]),
          [sum(byMonth.flat()), 'totalNumber', `SUM(N${FIRST}:N${last})`],
          ['', 'total'],
        ],
        19,
      ),
    ],
    after:
      '<mergeCells count="1"><mergeCell ref="A1:O1"/></mergeCells>' +
      `<conditionalFormatting sqref="B${FIRST}:M${last}"><cfRule type="colorScale" priority="1"><colorScale><cfvo type="min"/><cfvo type="max"/><color rgb="FFF5F8FF"/><color rgb="FF93B4FB"/></colorScale></cfRule></conditionalFormatting>` +
      '<drawing r:id="rId1"/>' +
      '<extLst><ext uri="{05C60535-1F16-4fd2-B633-F4F36F0B64E0}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:sparklineGroups xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main">' +
      '<x14:sparklineGroup lineWeight="1.5" displayEmptyCellsAs="gap" high="1"><x14:colorSeries rgb="FF2563EB"/><x14:colorHigh rgb="FFF59E0B"/>' +
      `<x14:sparklines>${regions.map((_, i) => sparkline(FIRST + i)).join('')}</x14:sparklines></x14:sparklineGroup></x14:sparklineGroups></ext></extLst>`,
  });
}

const PRODUCTS = [
  ['Sensors', 'Temperature, humidity and pressure sensors', 'https://example.com/sensors'],
  ['Controllers', 'Programmable logic controllers', 'https://example.com/controllers'],
  ['Cables', 'Shielded signal and power cables', 'https://example.com/cables'],
  ['Enclosures', 'IP66 steel and polycarbonate enclosures', 'https://example.com/enclosures'],
  ['Software', 'Monitoring dashboards and licences', 'https://example.com/software'],
];

const productsSheet = () =>
  sheet({
    view: '/>',
    cols: [13, 44, 34],
    rows: [
      rowXml(1, ['Product', 'Description', 'Datasheet'].map((text) => [text, 'head'])),
      ...PRODUCTS.map(([name, text, link], i) => rowXml(i + 2, [[name, 'name'], [text, 'plain'], [link, 'link']])),
    ],
    after: `<hyperlinks>${PRODUCTS.map((_, i) => `<hyperlink ref="C${i + 2}" r:id="rId${i + 1}"/>`).join('')}</hyperlinks>`,
  });

// ---------- Charts ----------

const fill = (color) => `<c:spPr><a:solidFill><a:srgbClr val="${color}"/></a:solidFill></c:spPr>`;
const strings = (ref, list) =>
  `<c:strRef><c:f>${ref}</c:f><c:strCache><c:ptCount val="${list.length}"/>${list.map((v, i) => `<c:pt idx="${i}"><c:v>${esc(v)}</c:v></c:pt>`).join('')}</c:strCache></c:strRef>`;
const numbers = (ref, list) =>
  `<c:numRef><c:f>${ref}</c:f><c:numCache><c:formatCode>#,##0,</c:formatCode><c:ptCount val="${list.length}"/>${list.map((v, i) => `<c:pt idx="${i}"><c:v>${Math.round(v)}</c:v></c:pt>`).join('')}</c:numCache></c:numRef>`;
const textSize = (size, bold = 0) =>
  `<a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="${size * 100}" b="${bold}"><a:solidFill><a:srgbClr val="374151"/></a:solidFill></a:defRPr></a:pPr>`;

const chart = (title, plots, legend) =>
  `${XML}<c:chartSpace xmlns:c="${DRAWING}/chart" xmlns:a="${DRAWING}/main" xmlns:r="${REL}"><c:roundedCorners val="0"/><c:chart>` +
  `<c:title><c:tx><c:rich>${textSize(13, 1)}<a:r><a:rPr lang="en-US" sz="1300" b="1"><a:solidFill><a:srgbClr val="1E3A8A"/></a:solidFill></a:rPr><a:t>${esc(title)}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>` +
  `<c:autoTitleDeleted val="0"/><c:plotArea><c:layout/>${plots}</c:plotArea><c:legend><c:legendPos val="${legend}"/><c:overlay val="0"/></c:legend><c:plotVisOnly val="1"/><c:dispBlanksAs val="gap"/></c:chart>` +
  '<c:spPr><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:ln w="9525"><a:solidFill><a:srgbClr val="E5E7EB"/></a:solidFill></a:ln></c:spPr>' +
  `<c:txPr>${textSize(9)}<a:endParaRPr lang="en-US"/></a:p></c:txPr></c:chartSpace>`;

function monthsChart(regions, byMonth) {
  const series = regions.map((region, i) => {
    const row = FIRST + i;
    return `<c:ser><c:idx val="${i}"/><c:order val="${i}"/><c:tx>${strings(`Summary!$A$${row}`, [region])}</c:tx>${fill(COLORS[i])}<c:invertIfNegative val="0"/><c:cat>${strings('Summary!$B$4:$M$4', MONTHS)}</c:cat><c:val>${numbers(`Summary!$B$${row}:$M$${row}`, byMonth[i])}</c:val></c:ser>`;
  });
  const line = (color) => `<c:spPr><a:ln w="9525"><a:solidFill><a:srgbClr val="${color}"/></a:solidFill></a:ln></c:spPr>`;
  return chart(
    'Sales by month',
    `<c:barChart><c:barDir val="col"/><c:grouping val="stacked"/><c:varyColors val="0"/>${series.join('')}<c:gapWidth val="55"/><c:overlap val="100"/><c:axId val="1"/><c:axId val="2"/></c:barChart>` +
      `<c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:numFmt formatCode="General" sourceLinked="0"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/>${line('9CA3AF')}<c:crossAx val="2"/><c:crosses val="autoZero"/></c:catAx>` +
      `<c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:majorGridlines>${line('E5E7EB')}</c:majorGridlines><c:numFmt formatCode="#,##0," sourceLinked="0"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:spPr><a:ln><a:noFill/></a:ln></c:spPr><c:crossAx val="1"/><c:crosses val="autoZero"/></c:valAx>`,
    'b',
  );
}

function regionsChart(regions, byMonth) {
  const years = byMonth.map((list) => list.reduce((a, b) => a + b, 0));
  const last = FIRST + regions.length - 1;
  return chart(
    'Share of the year',
    `<c:doughnutChart><c:varyColors val="1"/><c:ser><c:idx val="0"/><c:order val="0"/>${regions
      .map((_, i) => `<c:dPt><c:idx val="${i}"/><c:bubble3D val="0"/>${fill(COLORS[i])}</c:dPt>`)
      .join('')}` +
      '<c:dLbls><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="900" b="1"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:defRPr></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr><c:showLegendKey val="0"/><c:showVal val="0"/><c:showCatName val="0"/><c:showSerName val="0"/><c:showPercent val="1"/><c:showBubbleSize val="0"/><c:showLeaderLines val="0"/></c:dLbls>' +
      `<c:cat>${strings(`Summary!$A$${FIRST}:$A$${last}`, regions)}</c:cat><c:val>${numbers(`Summary!$N$${FIRST}:$N$${last}`, years)}</c:val></c:ser><c:firstSliceAng val="0"/><c:holeSize val="58"/></c:doughnutChart>`,
    'r',
  );
}

/** A chart between two cells, each given as [column, row] from 0. */
const anchor = (id, name, [c0, r0], [c1, r1]) =>
  `<xdr:twoCellAnchor><xdr:from><xdr:col>${c0}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>${r0}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>${c1}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>${r1}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>` +
  `<xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="${id + 1}" name="${name}"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="${DRAWING}/chart"><c:chart xmlns:c="${DRAWING}/chart" r:id="rId${id}"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor>`;

/** The sample as a file. `orders`: `{ id, date, region, product, units, price }`. */
export async function salesReport(orders, regions) {
  const byMonth = regions.map((region) =>
    MONTHS.map((_, month) =>
      orders.filter((o) => o.region === region && o.date.getUTCMonth() === month).reduce((sum, o) => sum + o.units * o.price, 0),
    ),
  );
  texts.clear();
  const zip = new JSZip();
  const types = [];
  const part = (path, type, content) => {
    types.push(`<Override PartName="/${path}" ContentType="${TYPE}.${type}+xml"/>`);
    zip.file(path, content);
  };
  const sheets = ['Orders', 'Summary', 'Products'];
  [ordersSheet(orders), summarySheet(regions, byMonth), productsSheet()].forEach((content, i) =>
    part(`xl/worksheets/sheet${i + 1}.xml`, 'spreadsheetml.worksheet', content),
  );
  zip.file('xl/worksheets/_rels/sheet1.xml.rels', relations([['rId1', 'table', '../tables/table1.xml']]));
  zip.file('xl/worksheets/_rels/sheet2.xml.rels', relations([['rId1', 'drawing', '../drawings/drawing1.xml']]));
  zip.file(
    'xl/worksheets/_rels/sheet3.xml.rels',
    relations(PRODUCTS.map(([, , link], i) => [`rId${i + 1}`, 'hyperlink', link, ' TargetMode="External"'])),
  );
  part('xl/tables/table1.xml', 'spreadsheetml.table', table(orders.length + 1));
  part(
    'xl/drawings/drawing1.xml',
    'drawing',
    `${XML}<xdr:wsDr xmlns:xdr="${DRAWING}/spreadsheetDrawing" xmlns:a="${DRAWING}/main" xmlns:r="${REL}">${anchor(1, 'Sales by month', [0, 11], [9, 26])}${anchor(2, 'Share of the year', [9, 11], [15, 26])}</xdr:wsDr>`,
  );
  zip.file('xl/drawings/_rels/drawing1.xml.rels', relations([['rId1', 'chart', '../charts/chart1.xml'], ['rId2', 'chart', '../charts/chart2.xml']]));
  part('xl/charts/chart1.xml', 'drawingml.chart', monthsChart(regions, byMonth));
  part('xl/charts/chart2.xml', 'drawingml.chart', regionsChart(regions, byMonth));
  part('xl/styles.xml', 'spreadsheetml.styles', styles());
  part(
    'xl/sharedStrings.xml',
    'spreadsheetml.sharedStrings',
    `${XML}<sst xmlns="${MAIN}" uniqueCount="${texts.size}">${[...texts.keys()].map((text) => `<si><t>${esc(text)}</t></si>`).join('')}</sst>`,
  );
  part(
    'xl/workbook.xml',
    'spreadsheetml.sheet.main',
    `${XML}<workbook xmlns="${MAIN}" xmlns:r="${REL}"><bookViews><workbookView activeTab="0"/></bookViews><sheets>${sheets.map((name, i) => `<sheet name="${name}" sheetId="${i + 1}" r:id="rId${i + 1}"/>`).join('')}</sheets></workbook>`,
  );
  zip.file(
    'xl/_rels/workbook.xml.rels',
    relations([
      ...sheets.map((_, i) => [`rId${i + 1}`, 'worksheet', `worksheets/sheet${i + 1}.xml`]),
      ['rId4', 'styles', 'styles.xml'],
      ['rId5', 'sharedStrings', 'sharedStrings.xml'],
    ]),
  );
  zip.file('_rels/.rels', relations([['rId1', 'officeDocument', 'xl/workbook.xml']]));
  zip.file(
    '[Content_Types].xml',
    `${XML}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>${types.join('')}</Types>`,
  );
  return zip.generateAsync({ type: 'nodebuffer', compression: 'DEFLATE' });
}
