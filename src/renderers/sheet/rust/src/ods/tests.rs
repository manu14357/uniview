use uniview_opc::testing::{zip, Random};

use super::*;
use crate::conditional::Test;
use crate::drawing::{Anchor, Content};
use crate::formula::DIV0;
use crate::grid::{Range, Value};

const SPACES: &str = "xmlns:office='o' xmlns:style='s' xmlns:text='t' xmlns:table='tb' xmlns:draw='d' xmlns:fo='f' xmlns:xlink='x' xmlns:svg='v' xmlns:number='n' xmlns:calcext='c'";

/// A document with the given styles, tables, and what follows them.
fn content(styles: &str, tables: &str, after: &str) -> String {
    format!(
        "<?xml version='1.0'?><office:document-content {SPACES}><office:automatic-styles>\
         <style:style style:name='co1' style:family='table-column'><style:table-column-properties style:column-width='1in'/></style:style>\
         <style:style style:name='ro1' style:family='table-row'><style:table-row-properties style:row-height='0.5in'/></style:style>\
         <style:style style:name='ce1' style:family='table-cell'><style:table-cell-properties fo:background-color='#ffff00'/></style:style>\
         <style:style style:name='T1' style:family='text'><style:text-properties fo:font-weight='bold'/></style:style>\
         <style:style style:name='gone' style:family='table'><style:table-properties table:display='false'/></style:style>{styles}\
         </office:automatic-styles><office:body><office:spreadsheet>{tables}{after}</office:spreadsheet></office:body></office:document-content>"
    )
}

fn pack(content: &str) -> Vec<u8> {
    zip(&[("mimetype", "application/vnd.oasis.opendocument.spreadsheet"), ("content.xml", content), ("Pictures/1.png", "png")])
}

fn table(inside: &str) -> String {
    content("", &format!("<table:table table:name='One'>{inside}</table:table>"), "")
}

fn read(data: Vec<u8>, index: usize) -> Result<(Book, Sheet), String> {
    let (mut book, mut source) = crate::open::open(data, "ods", None)?;
    let (mut sheet, reader) = source.sheet(index, &mut book);
    if let Some(mut reader) = reader {
        while !reader.read(&mut sheet, &mut book) {}
    }
    Ok((book, sheet))
}

fn value(sheet: &Sheet, at: &str) -> Value {
    let at = Range::parse(at).unwrap();
    sheet.grid.cell(at.r0, at.c0).map_or(Value::Blank, |cell| cell.value())
}

fn text<'a>(sheet: &'a Sheet, at: &str) -> &'a str {
    match value(sheet, at) {
        Value::Own(n) => sheet.strings.get(n),
        value => panic!("{at} is {value:?}"),
    }
}

#[test]
fn every_kind_of_cell() {
    let (_, sheet) = read(
        pack(&table(
            "<table:table-row><table:table-cell office:value-type='float' office:value='1.5'><text:p>1.50</text:p></table:table-cell>\
             <table:table-cell office:value-type='date' office:date-value='2024-01-02T12:00:00'><text:p>2 Jan</text:p></table:table-cell>\
             <table:table-cell office:value-type='date' office:date-value='1850-01-02'><text:p>2 Jan 1850</text:p></table:table-cell>\
             <table:table-cell office:value-type='time' office:time-value='PT06H00M00S'/>\
             <table:table-cell office:value-type='boolean' office:boolean-value='true'/>\
             <table:table-cell office:value-type='string' office:string-value='' calcext:value-type='error'><text:p>#DIV/0!</text:p></table:table-cell>\
             <table:table-cell office:value-type='percentage' office:value='0.5'/></table:table-row>\
             <table:table-row><table:table-cell office:value-type='string'><text:p>a &lt; b</text:p></table:table-cell>\
             <table:table-cell office:value-type='string' table:formula='of:=IF([.A1]>1;&quot;x&quot;;2)'><text:p>one</text:p><text:p>two</text:p></table:table-cell>\
             <table:table-cell office:value-type='string' office:string-value='hidden'/></table:table-row>",
        )),
        0,
    )
    .unwrap();
    assert_eq!([value(&sheet, "A1"), value(&sheet, "B1"), value(&sheet, "D1")], [Value::Number(1.5), Value::Number(45_293.5), Value::Number(0.25)]);
    assert_eq!([value(&sheet, "E1"), value(&sheet, "F1"), value(&sheet, "G1")], [Value::Bool(true), Value::Error(DIV0), Value::Number(0.5)]);
    assert_eq!([text(&sheet, "C1"), text(&sheet, "A2"), text(&sheet, "B2"), text(&sheet, "C2")], ["2 Jan 1850", "a < b", "one\ntwo", "hidden"]);
}

#[test]
fn repeated_rows_and_cells() {
    let (book, sheet) = read(
        pack(&table(
            "<table:table-column table:style-name='co1' table:number-columns-repeated='2' table:default-cell-style-name='ce1'/>\
             <table:table-column table:style-name='co1' table:visibility='collapse' table:number-columns-repeated='1022'/>\
             <table:table-row table:style-name='ro1' table:number-rows-repeated='3'><table:table-cell table:number-columns-repeated='2' office:value-type='float' office:value='7'/><table:table-cell table:number-columns-repeated='1022'/></table:table-row>\
             <table:table-row table:number-rows-repeated='2' table:visibility='filter'><table:table-cell table:style-name='ce1' table:number-columns-repeated='1024'/></table:table-row>\
             <table:table-row><table:table-cell table:number-columns-repeated='3'/><table:table-cell office:value-type='float' office:value='9'/></table:table-row>\
             <table:table-row table:style-name='ro1' table:number-rows-repeated='1048570'><table:table-cell table:number-columns-repeated='1024'/></table:table-row>",
        )),
        0,
    )
    .unwrap();
    assert_eq!([value(&sheet, "B3"), value(&sheet, "D6"), value(&sheet, "C1")], [Value::Number(7.0), Value::Number(9.0), Value::Blank]);
    let rows: Vec<_> = sheet.grid.rows().iter().map(|r| (r.index, r.format.height, r.format.hidden)).collect();
    assert_eq!(rows, [(0, Some(36.0), false), (1, Some(36.0), false), (2, Some(36.0), false), (3, None, true), (4, None, true), (5, None, false)]);
    assert_eq!((sheet.default_height, sheet.columns[0].width, sheet.columns[1].hidden, sheet.columns[1].last), (Some(36.0), Some(96.0), true, 16_383));
    let yellow = sheet.grid.rows()[3].format.xf;
    assert!(book.styles.look(yellow, std::iter::empty()).is_visible());
    assert_eq!(sheet.grid.cell(0, 0).unwrap().xf, yellow, "cells without a style look like their column");
}

#[test]
fn a_file_that_claims_too_much_is_cut() {
    let cell = "<table:table-cell office:value-type='float' office:value='1' table:number-columns-repeated='16384'/>";
    let row = format!("<table:table-row table:number-rows-repeated='1048576'>{cell}</table:table-row>");
    let (_, sheet) = read(pack(&table(&row.repeat(4))), 0).unwrap();
    assert!(sheet.grid.cell_count() <= 4_000_000);
}

#[test]
fn what_is_in_and_over_cells() {
    let (book, sheet) = read(
        pack(&content(
            "",
            "<table:table table:name='One'><table:shapes><draw:frame svg:x='1in' svg:y='2in' svg:width='1in' svg:height='1in'><draw:image xlink:href='Pictures/1.png'/></draw:frame></table:shapes>\
             <table:table-row><table:table-cell table:number-columns-spanned='2' table:number-rows-spanned='3' office:value-type='string'><office:annotation><dc:creator>Ann</dc:creator><text:p>look</text:p></office:annotation>\
             <text:p>a<text:span text:style-name='T1'>b</text:span><text:a xlink:href='https://example.com/'>c</text:a></text:p></table:table-cell><table:covered-table-cell/>\
             <table:table-cell><draw:frame svg:width='1in' svg:height='1in'><draw:image xlink:href='Pictures/1.png'/></draw:frame></table:table-cell></table:table-row>\
             <calcext:conditional-formats><calcext:conditional-format calcext:target-range-address='One.A1:One.A9'><calcext:condition calcext:apply-style-name='ce1' calcext:value='&gt;5' calcext:base-cell-address='One.A1'/>\
             <calcext:color-scale><calcext:color-scale-entry calcext:value='0' calcext:type='minimum' calcext:color='#ff0000'/><calcext:color-scale-entry calcext:value='0' calcext:type='maximum' calcext:color='#00ff00'/></calcext:color-scale></calcext:conditional-format></calcext:conditional-formats></table:table>\
             <table:table table:name='Two &amp; more' table:style-name='gone'/>",
            "<table:named-expressions><table:named-range table:name='Total' table:cell-range-address='$One.$B$2:.$C$3'/></table:named-expressions>\
             <table:database-ranges><table:database-range table:target-range-address='One.A1:One.C9' table:display-filter-buttons='true'><table:filter><table:filter-condition table:field-number='1'/></table:filter></table:database-range></table:database-ranges>",
        )),
        0,
    )
    .unwrap();
    assert_eq!(text(&sheet, "A1"), "abc");
    let Value::Own(at) = value(&sheet, "A1") else { panic!() };
    assert_eq!(sheet.strings.runs(at).len(), 3);
    assert_eq!(sheet.merges, [Range { r0: 0, c0: 0, r1: 2, c1: 1 }]);
    assert_eq!(sheet.links[0].address.as_deref(), Some("https://example.com/"));
    assert_eq!((sheet.comments[0].author.as_str(), sheet.comments[0].text.as_str()), ("Ann", "look"));
    assert_eq!(sheet.drawings.len(), 2);
    assert!(matches!(sheet.drawings[0].anchor, Anchor::Fixed(x, y, ..) if (x, y) == (96.0, 192.0)));
    assert!(matches!((&sheet.drawings[1].anchor, &sheet.drawings[1].content), (Anchor::Sized(corner, ..), Content::Picture(p)) if corner.col == 2 && &**p == "Pictures/1.png"));
    assert!(matches!(sheet.conditionals[0].rules.iter().map(|r| &r.test).collect::<Vec<_>>()[..], [Test::Cell(..), Test::Scale(_)]));
    assert_eq!((sheet.filters[0].range.c1, &sheet.filters[0].active[..]), (2, &[1][..]));
    assert_eq!((&*book.names[0].name, &*book.names[0].place), ("Total", "'One'!B2:C3"));
    let sheets: Vec<_> = book.sheets.iter().map(|s| (s.name.as_str(), s.visibility)).collect();
    assert_eq!(sheets, [("One", Visibility::Visible), ("Two & more", Visibility::Hidden)]);
}

#[test]
fn days_counted_from_1904_and_files_in_one_piece() {
    let tables = "<table:calculation-settings><table:null-date table:date-value='1904-01-01'/></table:calculation-settings><table:table table:name='One'><table:table-row><table:table-cell office:value-type='date' office:date-value='1904-01-02'/></table:table-row></table:table>";
    let text = content("", tables, "");
    let (book, sheet) = read(pack(&text), 0).unwrap();
    assert_eq!((book.date1904, value(&sheet, "A1")), (true, Value::Number(1.0)));
    let flat = text.replace("xmlns:office='o'", "xmlns:office='urn:oasis:names:tc:opendocument:xmlns:office:1.0'").into_bytes();
    assert_eq!(value(&read(flat, 0).unwrap().1, "A1"), Value::Number(1.0));
}

#[test]
fn what_is_refused() {
    let error = |files: &[(&str, &str)]| read(zip(files), 0).map(|_| ()).unwrap_err();
    let secret = [("content.xml", "x"), ("META-INF/manifest.xml", "<m><manifest:encryption-data/></m>")];
    assert!(error(&secret).starts_with("[unsupported] This OpenDocument file has a password"));
    assert!(error(&[("content.xml", "<office:document-content><office:body><office:text/></office:body></office:document-content>")]).starts_with("[unsupported]"));
    assert!(error(&[("content.xml", &content("", "", ""))]).starts_with("[damaged]"));
}

#[test]
fn damaged_documents_never_stop_the_reader() {
    let inside = "<table:table-column table:style-name='co1' table:number-columns-repeated='1024'/><table:table-row table:number-rows-repeated='30'><table:table-cell table:style-name='ce1' table:number-columns-spanned='2' office:value-type='string'><text:p>a<text:span text:style-name='T1'>b</text:span></text:p></table:table-cell><table:covered-table-cell/><table:table-cell office:value-type='date' office:date-value='2024-01-01'><text:p>x</text:p></table:table-cell></table:table-row>";
    let text = table(inside).into_bytes();
    let mut random = Random(11);
    for _ in 0..3000 {
        let damaged = String::from_utf8_lossy(&random.damaged(&text)).into_owned();
        let _ = read(pack(&damaged), 0);
    }
}
