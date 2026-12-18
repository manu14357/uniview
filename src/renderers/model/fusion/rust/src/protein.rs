//! The colours of materials. A package holds each as a list of values, and
//! schemas that tell which value is which.

use std::collections::HashMap;

use crate::segment::Fields;
use crate::zip::{self, Entry};

const PAGE: usize = 136;
/// Schemas build on each other only a few levels deep.
const DEEPEST: usize = 16;

/// One value of a schema.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Member {
    name: String,
    kind: String,
    /// The value has a unit, can come from another material, or is a list.
    unit: bool,
    connects: bool,
    many: bool,
}

#[derive(Default)]
struct Schema {
    base: String,
    members: Vec<Member>,
}

/// The colours of one package by the names of the materials.
pub fn colors(package: &[u8]) -> HashMap<String, [u8; 4]> {
    let mut colors = HashMap::new();
    let Some(entries) = zip::entries(package) else { return colors };
    let Some(data) = entries.iter().find(|entry| entry.file() == "InstanceProperties.bin").and_then(Entry::read) else { return colors };
    let mut schemas = HashMap::new();
    for record in records(&data) {
        let mut c = Fields { data: &record, at: 0 };
        let mut text = || c.short_text().map(|text| String::from_utf8_lossy(text).into_owned());
        let (Some(schema), Some(asset), Some(base), Some(_)) = (text(), text(), text(), text()) else { continue };
        // Physical properties have no colour.
        if schema.starts_with("Structural") || schema.starts_with("Thermal") || schema.starts_with("PhysMat") {
            continue;
        }
        let members = schemas.entry(schema.clone()).or_insert_with(|| members(&entries, &schema));
        if let Some(color) = color(c, &schema, members) {
            colors.entry(base).or_insert(color);
            colors.insert(asset, color);
        }
    }
    colors
}

/// Joins the pages that belong together.
fn records(data: &[u8]) -> Vec<Vec<u8>> {
    let mut records: Vec<Vec<u8>> = Vec::new();
    for page in data.get(16..).unwrap_or_default().chunks_exact(PAGE) {
        let used = usize::from(u16::from_le_bytes([page[4], page[5]])).min(PAGE - 8);
        if page[6] == 1 || records.is_empty() {
            records.push(Vec::new());
        }
        if let Some(record) = records.last_mut() {
            record.extend_from_slice(&page[8..8 + used]);
        }
    }
    records
}

/// The values of a schema and those it builds on, in the order they are stored.
fn members(entries: &[Entry], name: &str) -> Vec<Member> {
    let mut members = Vec::new();
    let mut next = name.to_owned();
    for _ in 0..DEEPEST {
        let file = format!("{next}.xml");
        let Some(text) = entries.iter().find(|entry| entry.file() == file).and_then(Entry::read) else { break };
        let schema = schema(&String::from_utf8_lossy(&text));
        members.extend(schema.members);
        next = schema.base;
    }
    members.sort();
    members.dedup_by(|a, b| a.name == b.name);
    members
}

fn schema(text: &str) -> Schema {
    let mut schema = Schema::default();
    for tag in text.split('<').skip(1) {
        let tag = tag.split('>').next().unwrap_or_default();
        let kind = tag.split([' ', '/']).next().unwrap_or_default();
        let value = |name: &str| {
            let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
            tag[start..].split('"').next()
        };
        if kind == "Base" {
            schema.base = value("val").unwrap_or_default().to_owned();
        }
        let stored = matches!(
            kind,
            "Boolean" | "Integer" | "Choice" | "Float" | "Distance" | "Color" | "String" | "Uuid" | "URL" | "TextureURI" | "Reference"
        );
        let said = |name| value(name) == Some("true");
        let Some(name) = value("id").filter(|name| stored && *name != "AssetLibID") else { continue };
        if !said("readonly") && !said("definitionIteratorData") {
            schema.members.push(Member {
                name: name.to_owned(),
                kind: kind.to_owned(),
                unit: value("unit").is_some(),
                connects: value("allowconnectedassets").is_some(),
                many: said("allowmultiplevalues"),
            });
        }
    }
    schema
}

/// Goes through the values up to the one that is the colour.
fn color(mut c: Fields, schema: &str, members: &[Member]) -> Option<[u8; 4]> {
    let wanted = match schema {
        "GenericSchema" => "generic_diffuse",
        "MetalSchema" => "metal_color",
        "MetallicPaintSchema" => "metallicpaint_base_color",
        "PlasticVinylSchema" => "plasticvinyl_color",
        "PrismOpaqueSchema" => "opaque_albedo",
        "PrismMetalSchema" => "metal_f0",
        "PrismTransparentSchema" => "transparent_color",
        "PrismLayeredSchema" => "layered_diffuse",
        "PrismGlazingSchema" => "glazing_transmission_color",
        "GlazingSchema" => "glazing_transmittance_map",
        "SolidGlassSchema" => "solidglass_transmittance_custom_color",
        "CeramicSchema" => "ceramic_color",
        "ConcreteSchema" => "concrete_color",
        "WallPaintSchema" => "wallpaint_color",
        "WaterSchema" => "water_tint_color",
        "StoneSchema" => "stone_color",
        "HardwoodSchema" => "hardwood_color",
        "MasonryCMUSchema" => "masonrycmu_color",
        _ => "surface_albedo",
    };
    let (mut tint, mut found, mut clear) = (None, None, 0.0);
    for member in members {
        let count = if member.many { c.count(1)? } else { 1 };
        for _ in 0..count {
            let name = member.name.as_str();
            match member.kind.as_str() {
                "Boolean" => {
                    let on = c.flag()?;
                    if name == "common_Tint_toggle" && !on {
                        tint = None;
                    }
                }
                "Integer" | "Choice" => drop(c.u32()?),
                "Float" | "Distance" => {
                    if member.unit {
                        c.u32()?;
                    }
                    let value = c.f64()?;
                    if name == "generic_transparency" {
                        clear = value;
                    }
                }
                "Color" => {
                    let color = [c.f64()?, c.f64()?, c.f64()?, c.f64()?];
                    if name == "common_Tint_color" {
                        tint = Some(color);
                    } else if name == wanted {
                        found = Some(color);
                    }
                }
                "Reference" => {}
                _ => drop(c.short_text()?),
            }
        }
        if member.connects && c.flag()? {
            c.flag()?;
            for _ in 0..c.count(4)? {
                c.short_text()?;
            }
        }
    }
    let color = tint.or(found)?;
    // Glass that is fully clear would not be seen at all.
    let solid = if schema.contains("Transparent") || schema.contains("Gla") { 0.4 } else { (1.0 - clear).clamp(0.2, 1.0) };
    let [r, g, b] = [color[0], color[1], color[2]].map(|part| (part.clamp(0.0, 1.0) * 255.0).round() as u8);
    Some([r, g, b, (solid * 255.0f64).round() as u8])
}

#[cfg(test)]
mod tests {
    use super::colors;
    use crate::zip::stored;

    const GENERIC: &str = r#"<Schema><Base val="CommonSchema"/><Float id="generic_transparency"/>
        <Color id="generic_diffuse" allowconnectedassets="true"/><Boolean id="shown" readonly="true"/></Schema>"#;
    const COMMON: &str = r#"<Schema><String id="common_name"/><String id="AssetLibID"/></Schema>"#;

    /// One material that is half clear red, with a long name so that it
    /// needs two pages.
    fn properties() -> Vec<u8> {
        let mut record = Vec::new();
        let text = |record: &mut Vec<u8>, text: &[u8]| {
            record.extend_from_slice(&(text.len() as u32).to_le_bytes());
            record.extend_from_slice(text);
        };
        for part in [&b"GenericSchema"[..], b"Asset1", b"Red", b"Library"] {
            text(&mut record, part);
        }
        text(&mut record, &[b'n'; 100]);
        [1.0f64, 0.0, 0.0, 1.0].iter().for_each(|part| record.extend_from_slice(&part.to_le_bytes()));
        record.push(0);
        record.extend_from_slice(&0.5f64.to_le_bytes());
        let mut data = vec![0; 16];
        for (i, part) in record.chunks(128).enumerate() {
            let mut page = [0u8; 136];
            page[4..6].copy_from_slice(&(part.len() as u16).to_le_bytes());
            page[6] = u8::from(i == 0);
            page[8..8 + part.len()].copy_from_slice(part);
            data.extend_from_slice(&page);
        }
        data
    }

    #[test]
    fn finds_the_colour() {
        let properties = properties();
        let package = stored(&[("GenericSchema.xml", GENERIC.as_bytes()), ("CommonSchema.xml", COMMON.as_bytes()), ("InstanceProperties.bin", &properties)]);
        let found = colors(&package);
        assert_eq!(found.get("Asset1"), Some(&[255, 0, 0, 128]));
        assert_eq!(found.get("Red"), Some(&[255, 0, 0, 128]));
        for cut in 0..package.len() {
            assert!(colors(&package[..cut]).len() <= 2);
        }
    }
}
