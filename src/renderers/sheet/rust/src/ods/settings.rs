//! How the sheets were seen last, which LibreOffice keeps apart from them.

use std::collections::HashMap;

use uniview_opc::xml::{Event, Reader};

use crate::grid::{MAX_COLS, MAX_ROWS};
use crate::sheet::View;

#[derive(Debug, Default)]
pub struct Settings {
    pub views: HashMap<String, View>,
    /// The sheet that was open.
    pub active: Option<String>,
}

/// The value of the split when rows or columns stay in place.
const FROZEN: &str = "2";

pub fn read(text: &str) -> Settings {
    let mut settings = Settings::default();
    let Some(start) = text.find("<office:settings") else { return settings };
    let mut reader = Reader::new(&text[start..]);
    // The entry of a sheet that is being read, and whether it is split.
    let (mut name, mut view) = (None::<String>, View::default());
    let (mut split, mut frozen) = ((0, 0), (false, false));
    while let Some(event) = reader.next_event() {
        match event {
            Event::Start(tag) if tag.name == "config-item-map-entry" => {
                name = tag.attr_any("name").map(|name| name.into_owned());
                (view, split, frozen) = (View::default(), (0, 0), (false, false));
            }
            Event::End { name: "config-item-map-entry", .. } => {
                if let Some(name) = name.take() {
                    view.frozen = (if frozen.0 { split.0 } else { 0 }, if frozen.1 { split.1 } else { 0 });
                    settings.views.insert(name, std::mem::take(&mut view));
                }
            }
            Event::Start(tag) if tag.name == "config-item" => {
                let key = tag.attr_any("name").unwrap_or_default();
                let value = reader.text();
                let value = value.trim();
                let place = |most: u32| value.parse::<u32>().unwrap_or(0).min(most - 1);
                // The same names stand for the whole document in other places.
                match (&*key, name.is_some()) {
                    ("ActiveTable", _) => settings.active = Some(value.to_string()),
                    ("ShowGrid", true) => view.gridlines = value != "false",
                    ("HorizontalSplitMode", true) => frozen.1 = value == FROZEN,
                    ("VerticalSplitMode", true) => frozen.0 = value == FROZEN,
                    ("HorizontalSplitPosition", true) if frozen.1 => split.1 = place(MAX_COLS),
                    ("VerticalSplitPosition", true) if frozen.0 => split.0 = place(MAX_ROWS),
                    _ => {}
                }
            }
            // The cells of a document in one piece.
            Event::Start(tag) if tag.name == "body" => return settings,
            _ => {}
        }
    }
    settings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frozen_rows_and_the_open_sheet() {
        let item = |name: &str, value: &str| format!("<config:config-item config:name='{name}'>{value}</config:config-item>");
        let text = format!(
            "<office:document-settings xmlns:office='o' xmlns:config='c'><office:settings><config:config-item-map-entry><config:config-item-map-named config:name='Tables'>\
             <config:config-item-map-entry config:name='A &amp; B'>{}{}{}{}</config:config-item-map-entry></config:config-item-map-named>{}</config:config-item-map-entry></office:settings></office:document-settings>",
            item("VerticalSplitMode", "2"),
            item("VerticalSplitPosition", "3"),
            item("HorizontalSplitPosition", "4000"),
            item("ShowGrid", "false"),
            item("ActiveTable", "A & B".replace('&', "&amp;").as_str()),
        );
        let settings = read(&text);
        let view = &settings.views["A & B"];
        assert_eq!((view.frozen, view.gridlines), ((3, 0), false));
        assert_eq!(settings.active.as_deref(), Some("A & B"));
        assert!(read("").views.is_empty());
    }
}
