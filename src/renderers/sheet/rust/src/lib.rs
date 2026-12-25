//! Spreadsheet engine of UniView: reads workbooks and gives the page the cells
//! that are in view.

#[cfg(all(target_arch = "wasm32", feature = "engine"))]
mod api;
pub mod art;
pub mod book;
pub mod bytes;
pub mod chart_cells;
pub mod color;
pub mod conditional;
pub mod csv;
pub mod document;
pub mod drawing;
pub mod formula;
pub mod grid;
pub mod html;
pub mod json;
pub mod layout;
pub mod looks;
pub mod numfmt;
pub mod ods;
pub mod open;
pub mod parts;
pub mod sheet;
pub mod sparkline;
pub mod strings;
pub mod style;
pub mod table;
pub mod tags;
pub mod text;
pub mod tile;
pub mod xls;
pub mod xlsb;
pub mod xlsx;
pub mod xml2003;
