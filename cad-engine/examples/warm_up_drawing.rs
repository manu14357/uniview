//! Writes the drawings the engine warms up on (`warm_up` in `src/lib.rs`):
//! some of every common entity, in each family of DWG file formats, so that
//! most of the code a real drawing needs has run before one is opened.
//!
//! cargo run --release --example warm_up_drawing -- assets

use caddyrust::entities::hatch::{BoundaryEdge, BoundaryPath, HatchPattern, HatchPatternLine, PolylineEdge};
use caddyrust::entities::*;
use caddyrust::tables::{Layer, LineType, LineTypeElement};
use caddyrust::types::{Color, DxfVersion, LineWeight, Vector2, Vector3};
use caddyrust::{BlockRecord, CadDocument, DwgWriter, TableEntry};
use std::path::PathBuf;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn at(x: f64, y: f64) -> Vector3 {
    Vector3::new(x, y, 0.0)
}

fn boundary(x: f64, y: f64) -> BoundaryPath {
    let mut path = BoundaryPath::new();
    let corners = [(0.0, 0.0), (40.0, 0.0), (45.0, 25.0), (20.0, 40.0), (0.0, 30.0)];
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        corners.iter().map(|c| Vector2::new(x + c.0, y + c.1)).collect(),
        true,
    )));
    path
}

/// One group of entities at (x, y). `n` varies the values.
fn group(x: f64, y: f64, n: usize) -> Vec<EntityType> {
    let angle = n as f64 * 0.37;
    let mut out = vec![
        EntityType::Line(Line::from_coords(x, y, 0.0, x + 60.0, y + 10.0, 0.0)),
        EntityType::Circle(Circle::from_coords(x + 20.0, y + 60.0, 0.0, 12.0)),
        EntityType::Arc(Arc::from_coords(x + 60.0, y + 60.0, 0.0, 15.0, angle, angle + 2.0)),
        EntityType::Ellipse(Ellipse::from_center_axes(at(x + 90.0, y + 60.0), at(14.0, 5.0), 0.5)),
        EntityType::Point(Point::at(at(x + 5.0, y + 5.0))),
        EntityType::Solid(Solid::new(at(x, y), at(x + 5.0, y), at(x, y + 5.0), at(x + 5.0, y + 5.0))),
    ];

    let mut polyline = LwPolyline::new();
    for (i, bulge) in [0.0, 0.4, 0.0, -1.0, 0.0].into_iter().enumerate() {
        polyline.add_point_with_bulge(Vector2::new(x + i as f64 * 12.0, y + 20.0 + (i % 2) as f64 * 9.0), bulge);
    }
    polyline.constant_width = if n.is_multiple_of(3) { 1.5 } else { 0.0 };
    out.push(EntityType::LwPolyline(polyline));

    out.push(EntityType::Spline(Spline::from_control_points(
        3,
        (0..7).map(|i| at(x + i as f64 * 9.0, y + 80.0 + ((i * 7 + n) % 5) as f64 * 4.0)).collect(),
    )));
    out.push(EntityType::Spline(Spline::from_fit_points(
        (0..5).map(|i| at(x + i as f64 * 9.0, y + 100.0 + ((i * 3 + n) % 4) as f64 * 4.0)).collect(),
    )));

    for (i, value) in ["SECTION A-A 1:50", "%%c12 %%p0.1 (TYP.)", "M8x1.25 - 6H, 45%%d"].into_iter().enumerate() {
        let mut text = Text::with_value(value, at(x + 110.0, y + i as f64 * 12.0));
        text.height = 5.0;
        text.rotation = if i == 2 { angle } else { 0.0 };
        if i == 1 {
            text.horizontal_alignment = TextHorizontalAlignment::Center;
            text.alignment_point = Some(at(x + 130.0, y + 12.0));
        }
        out.push(EntityType::Text(text));
    }
    let mut note = MText::with_value(
        "{\\H1.2x;GENERAL NOTES:}\\P1. ALL DIMENSIONS ARE IN {\\C1;mm} UNLESS NOTED.\\P2. \\LDo not scale\\l; \\S1/2; max.\\P3. Remove burrs and sharp edges",
        at(x + 110.0, y + 110.0),
    );
    note.height = 4.0;
    note.rectangle_width = 90.0;
    out.push(EntityType::MText(Box::new(note)));

    let mut solid = Hatch::solid();
    solid.add_path(boundary(x + 210.0, y));
    out.push(EntityType::Hatch(Box::new(solid)));
    let mut pattern = HatchPattern::new("ANSI31");
    for (angle, side, dashes) in [(0.785, -2.2, vec![]), (2.356, 2.2, vec![4.0, -2.0])] {
        pattern.add_line(HatchPatternLine {
            angle,
            base_point: Vector2::new(0.0, 0.0),
            offset: Vector2::new(side, 2.2),
            dash_lengths: dashes,
        });
    }
    let mut hatch = Hatch::with_pattern(pattern);
    hatch.add_path(boundary(x + 210.0, y + 50.0));
    out.push(EntityType::Hatch(Box::new(hatch)));

    let mut linear = DimensionLinear::horizontal(at(x, y), at(x + 60.0, y));
    linear.set_offset(-15.0);
    let mut aligned = DimensionAligned::new(at(x + 70.0, y), at(x + 100.0, y + 20.0));
    aligned.set_offset(8.0);
    for dimension in [
        Dimension::Linear(linear),
        Dimension::Aligned(aligned),
        Dimension::Radius(DimensionRadius::new(at(x + 20.0, y + 60.0), at(x + 32.0, y + 60.0))),
        Dimension::Diameter(DimensionDiameter::new(at(x + 48.0, y + 60.0), at(x + 72.0, y + 60.0))),
    ] {
        out.push(EntityType::Dimension(Box::new(dimension)));
    }
    out.push(EntityType::Leader(Leader::from_vertices(vec![
        at(x + 20.0, y + 48.0),
        at(x + 35.0, y + 40.0),
        at(x + 50.0, y + 40.0),
    ])));

    for i in 0..4 {
        let mut insert = Insert::new(if i % 2 == 0 { "BOLT" } else { "PLATE" }, at(x + 270.0 + i as f64 * 25.0, y + 30.0))
            .with_uniform_scale(0.5 + i as f64 * 0.3)
            .with_rotation(angle + i as f64);
        if i == 0 {
            let tag = AttributeEntity::new("ITEM".into(), format!("P-{n:03}"))
                .with_position(at(x + 270.0, y + 45.0))
                .with_height(4.0);
            insert.attributes.push(tag);
        }
        out.push(EntityType::Insert(insert));
    }
    out
}

fn add_block(doc: &mut CadDocument, name: &str, entities: Vec<EntityType>) -> Result<()> {
    let mut block = BlockRecord::new(name);
    let handle = doc.allocate_handle();
    block.set_handle(handle);
    block.block_entity_handle = doc.allocate_handle();
    block.block_end_handle = doc.allocate_handle();
    doc.block_records.add(block)?;
    for mut entity in entities {
        entity.common_mut().owner_handle = handle;
        doc.add_entity(entity)?;
    }
    Ok(())
}

fn build(version: DxfVersion) -> Result<CadDocument> {
    let mut doc = CadDocument::with_version(version);
    let mut center = LineType::dashed();
    center.name = "CENTER".to_string();
    center.elements.clear();
    for (i, length) in [20.0, 4.0, 4.0, 4.0].into_iter().enumerate() {
        center.add_element(if i % 2 == 0 { LineTypeElement::dash(length) } else { LineTypeElement::space(length) });
    }
    center.pattern_length = 32.0;
    doc.line_types.add(center)?;
    let layers: Vec<String> = (0..12).map(|i| format!("LAYER-{i}")).collect();
    for (i, name) in layers.iter().enumerate() {
        let mut layer = Layer::with_color(name, Color::from_index(1 + i as i16));
        layer.line_weight = LineWeight::Value([13, 18, 25, 50][i % 4]);
        layer.line_type = if i % 3 == 0 { "CENTER" } else { "Continuous" }.to_string();
        doc.layers.add(layer)?;
    }

    let hexagon = |r: f64| {
        let mut p = LwPolyline::from_points(
            (0..6).map(|i| (i as f64 * 1.0472).sin_cos()).map(|(s, c)| Vector2::new(r * c, r * s)).collect(),
        );
        p.close();
        EntityType::LwPolyline(p)
    };
    let circle = |r: f64| EntityType::Circle(Circle::from_coords(0.0, 0.0, 0.0, r));
    add_block(&mut doc, "BOLT", vec![hexagon(8.0), circle(5.0), circle(4.2)])?;
    add_block(
        &mut doc,
        "PLATE",
        vec![
            hexagon(12.0),
            EntityType::Insert(Insert::new("BOLT", at(3.0, 0.0)).with_uniform_scale(0.4)),
            EntityType::Text(Text::with_value("PL10", at(-6.0, -10.0))),
        ],
    )?;

    for n in 0..8 {
        for (i, mut entity) in group((n % 2) as f64 * 420.0, (n / 2) as f64 * 160.0, n).into_iter().enumerate() {
            entity.common_mut().layer = layers[(i + n) % layers.len()].clone();
            doc.add_entity(entity)?;
        }
    }

    // A sheet: a frame, a title and a view of model space.
    for (a, b) in [((0.0, 0.0), (420.0, 0.0)), ((420.0, 0.0), (420.0, 297.0)), ((0.0, 297.0), (0.0, 0.0))] {
        doc.add_paper_space_entity(EntityType::Line(Line::from_coords(a.0, a.1, 0.0, b.0, b.1, 0.0)))?;
    }
    doc.add_paper_space_entity(EntityType::Text(Text::with_value("DRAWING NO. 001", at(300.0, 10.0))))?;
    // The first viewport of a layout stands for the sheet itself.
    doc.add_paper_space_entity(EntityType::Viewport(Box::new(Viewport::model_space())))?;
    let mut view = Viewport::with_size(at(210.0, 160.0), 380.0, 250.0).with_view_target(at(400.0, 300.0));
    view.view_height = 420.0;
    view.id = 2;
    doc.add_paper_space_entity(EntityType::Viewport(Box::new(view)))?;
    Ok(doc)
}

fn main() -> Result<()> {
    let output = std::env::args_os().nth(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("assets"));
    std::fs::create_dir_all(&output)?;
    for (name, version) in [
        ("warm-up-2000.dwg", DxfVersion::AC1015),
        ("warm-up-2007.dwg", DxfVersion::AC1021),
        ("warm-up-2010.dwg", DxfVersion::AC1024),
    ] {
        let path = output.join(name);
        DwgWriter::write_to_file(&path, &build(version)?)?;
        println!("{} {} bytes", path.display(), std::fs::metadata(&path)?.len());
    }
    Ok(())
}
