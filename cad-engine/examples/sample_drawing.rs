//! Writes the demo's sample drawing, a small studio floor plan, as DWG and DXF.
//!
//! cargo run --release --example sample_drawing -- <output directory>

use caddyrust::entities::hatch::{BoundaryEdge, BoundaryPath, PolylineEdge};
use caddyrust::entities::*;
use caddyrust::tables::{Layer, LineType};
use caddyrust::types::{Color, DxfVersion, LineWeight, Vector2, Vector3};
use caddyrust::{BlockRecord, CadDocument, DwgWriter, DxfWriter, TableEntry};
use std::f64::consts::PI;
use std::path::PathBuf;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Plan {
    doc: CadDocument,
}

impl Plan {
    fn add(&mut self, mut entity: EntityType, layer: &str) -> Result<()> {
        entity.common_mut().layer = layer.to_string();
        self.doc.add_entity(entity)?;
        Ok(())
    }

    fn line(&mut self, layer: &str, a: (f64, f64), b: (f64, f64)) -> Result<()> {
        self.add(EntityType::Line(Line::from_coords(a.0, a.1, 0.0, b.0, b.1, 0.0)), layer)
    }

    fn polyline(&mut self, layer: &str, points: &[(f64, f64)], closed: bool) -> Result<()> {
        let mut pl = LwPolyline::from_points(points.iter().map(|&(x, y)| Vector2::new(x, y)).collect());
        if closed {
            pl.close();
        }
        self.add(EntityType::LwPolyline(pl), layer)
    }

    fn rect(&mut self, layer: &str, x: f64, y: f64, w: f64, h: f64) -> Result<()> {
        self.polyline(layer, &[(x, y), (x + w, y), (x + w, y + h), (x, y + h)], true)
    }

    fn text(&mut self, layer: &str, value: &str, x: f64, y: f64, height: f64) -> Result<()> {
        let mut text = Text::with_value(value, Vector3::new(x, y, 0.0));
        text.height = height;
        self.add(EntityType::Text(text), layer)
    }

    fn solid(&mut self, layer: &str, points: &[(f64, f64)], color: Color) -> Result<()> {
        let mut hatch = Hatch::solid();
        let mut path = BoundaryPath::new();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
            points.iter().map(|&(x, y)| Vector2::new(x, y)).collect(),
            true,
        )));
        hatch.add_path(path);
        let mut entity = EntityType::Hatch(Box::new(hatch));
        entity.common_mut().color = color;
        self.add(entity, layer)
    }

    /// A door: leaf line plus the swing arc, hinged at (x, y).
    fn door(&mut self, x: f64, y: f64, width: f64, start_angle: f64) -> Result<()> {
        let (s, c) = start_angle.sin_cos();
        self.line("A-DOOR", (x, y), (x + width * c, y + width * s))?;
        self.add(
            EntityType::Arc(Arc::from_coords(x, y, 0.0, width, start_angle - PI / 2.0, start_angle)),
            "A-DOOR",
        )
    }

    /// A dimension drawn from plain entities, so every reader shows it the same way.
    fn dimension(&mut self, a: (f64, f64), b: (f64, f64), offset: f64, label: &str) -> Result<()> {
        let horizontal = (a.1 - b.1).abs() < 1e-9;
        let (dx, dy) = if horizontal { (0.0, offset) } else { (offset, 0.0) };
        let p = (a.0 + dx, a.1 + dy);
        let q = (b.0 + dx, b.1 + dy);
        self.line("A-DIMS", a, (p.0 + dx.signum() * 150.0, p.1 + dy.signum() * 150.0))?;
        self.line("A-DIMS", b, (q.0 + dx.signum() * 150.0, q.1 + dy.signum() * 150.0))?;
        self.line("A-DIMS", p, q)?;
        for t in [p, q] {
            self.line("A-DIMS", (t.0 - 60.0, t.1 - 60.0), (t.0 + 60.0, t.1 + 60.0))?;
        }
        let mut text = Text::with_value(label, Vector3::new((p.0 + q.0) / 2.0 - 260.0, (p.1 + q.1) / 2.0 + 60.0, 0.0));
        text.height = 180.0;
        if !horizontal {
            text.rotation = PI / 2.0;
            text.insertion_point = Vector3::new(p.0 - 60.0, (p.1 + q.1) / 2.0 - 260.0, 0.0);
        }
        self.add(EntityType::Text(text), "A-DIMS")
    }
}

fn layer(name: &str, color: i16, weight: i16, linetype: &str) -> Layer {
    let mut layer = Layer::with_color(name, Color::from_index(color));
    layer.line_weight = LineWeight::Value(weight);
    layer.line_type = linetype.to_string();
    layer
}

fn build() -> Result<CadDocument> {
    let mut doc = CadDocument::with_version(DxfVersion::AC1032);
    let mut center = LineType::dashed();
    center.name = "CENTER".to_string();
    center.description = "Center ____ _ ____ _ ____".to_string();
    center.elements.clear();
    center.add_element(caddyrust::tables::LineTypeElement::dash(600.0));
    center.add_element(caddyrust::tables::LineTypeElement::space(150.0));
    center.add_element(caddyrust::tables::LineTypeElement::dash(150.0));
    center.add_element(caddyrust::tables::LineTypeElement::space(150.0));
    center.pattern_length = 1050.0;
    doc.line_types.add(center)?;
    for l in [
        layer("A-GRID", 8, 13, "CENTER"),
        layer("A-WALL", 7, 50, "Continuous"),
        layer("A-COLS", 252, 35, "Continuous"),
        layer("A-DOOR", 3, 25, "Continuous"),
        layer("A-GLAZ", 4, 25, "Continuous"),
        layer("A-FURN", 30, 18, "Continuous"),
        layer("A-TILE", 9, 9, "Continuous"),
        layer("A-DIMS", 1, 13, "Continuous"),
        layer("A-ANNO", 7, 18, "Continuous"),
    ] {
        doc.layers.add(l)?;
    }

    // A chair block, inserted around the table.
    let mut chair = BlockRecord::new("CHAIR");
    let chair_handle = doc.allocate_handle();
    chair.set_handle(chair_handle);
    chair.block_entity_handle = doc.allocate_handle();
    chair.block_end_handle = doc.allocate_handle();
    doc.block_records.add(chair)?;
    for entity in [
        EntityType::LwPolyline({
            let mut p = LwPolyline::from_points(vec![
                Vector2::new(-220.0, -200.0),
                Vector2::new(220.0, -200.0),
                Vector2::new(220.0, 200.0),
                Vector2::new(-220.0, 200.0),
            ]);
            p.close();
            p
        }),
        EntityType::Line(Line::from_coords(-220.0, 140.0, 0.0, 220.0, 140.0, 0.0)),
    ] {
        let mut entity = entity;
        entity.common_mut().owner_handle = chair_handle;
        entity.common_mut().layer = "A-FURN".to_string();
        doc.add_entity(entity)?;
    }

    let mut plan = Plan { doc };
    const W: f64 = 9000.0;
    const H: f64 = 6600.0;
    const T: f64 = 200.0;

    // Structural grid.
    for (i, x) in [0.0, 4500.0, W].iter().enumerate() {
        plan.line("A-GRID", (*x, -1500.0), (*x, H + 1500.0))?;
        plan.add(EntityType::Circle(Circle::from_coords(*x, H + 1900.0, 0.0, 400.0)), "A-GRID")?;
        plan.text("A-GRID", &((i + 1).to_string()), x - 110.0, H + 1790.0, 240.0)?;
    }
    for (i, y) in [0.0, H].iter().enumerate() {
        plan.line("A-GRID", (-1500.0, *y), (W + 1500.0, *y))?;
        plan.add(EntityType::Circle(Circle::from_coords(-1900.0, *y, 0.0, 400.0)), "A-GRID")?;
        plan.text("A-GRID", ["A", "B"][i], -2010.0, y - 120.0, 240.0)?;
    }

    // Floor tiles in the kitchen and bathroom.
    let mut x = 5900.0;
    while x < W - T {
        plan.line("A-TILE", (x, 4000.0), (x, H - T))?;
        x += 300.0;
    }
    let mut y = 4000.0;
    while y < H - T {
        plan.line("A-TILE", (5800.0, y), (W - T, y))?;
        y += 300.0;
    }

    // Outer walls (with openings for the entrance door and windows) and partitions.
    plan.polyline("A-WALL", &[(1000.0, 0.0), (0.0, 0.0), (0.0, H), (W, H), (W, 0.0), (2000.0, 0.0)], false)?;
    plan.polyline(
        "A-WALL",
        &[(1000.0, T), (T, T), (T, H - T), (W - T, H - T), (W - T, T), (2000.0, T)],
        false,
    )?;
    plan.line("A-WALL", (1000.0, 0.0), (1000.0, T))?;
    plan.line("A-WALL", (2000.0, 0.0), (2000.0, T))?;
    plan.rect("A-WALL", 5700.0, 3900.0, 100.0, H - T - 3900.0)?;
    plan.polyline("A-WALL", &[(5700.0, 3900.0), (6500.0, 3900.0)], false)?;
    plan.polyline("A-WALL", &[(7400.0, 3900.0), (W - T, 3900.0)], false)?;
    plan.polyline("A-WALL", &[(5800.0, 4000.0), (6500.0, 4000.0)], false)?;
    plan.polyline("A-WALL", &[(7400.0, 4000.0), (W - T, 4000.0)], false)?;

    // Columns at the grid intersections.
    for (cx, cy) in [(0.0, 0.0), (4500.0, 0.0), (W, 0.0), (0.0, H), (4500.0, H), (W, H)] {
        let s = 220.0;
        plan.solid(
            "A-COLS",
            &[(cx - s, cy - s), (cx + s, cy - s), (cx + s, cy + s), (cx - s, cy + s)],
            Color::from_index(252),
        )?;
    }

    // Windows on the south and east walls.
    for (x0, x1) in [(3000.0, 4200.0), (5600.0, 7600.0)] {
        for y in [0.0, T / 2.0, T] {
            plan.line("A-GLAZ", (x0, y), (x1, y))?;
        }
    }
    for y in [T / 2.0] {
        plan.line("A-GLAZ", (W - y, 1200.0), (W - y, 2800.0))?;
    }

    // Doors.
    plan.door(1000.0, T, 1000.0, PI / 2.0)?;
    plan.door(6500.0, 4000.0, 900.0, PI / 2.0)?;

    // Furniture.
    plan.rect("A-FURN", 600.0, 3900.0, 2000.0, 2400.0)?; // bed
    plan.rect("A-FURN", 700.0, 5800.0, 800.0, 450.0)?;
    plan.rect("A-FURN", 1700.0, 5800.0, 800.0, 450.0)?;
    plan.add(EntityType::Circle(Circle::from_coords(3700.0, 2400.0, 0.0, 600.0)), "A-FURN")?; // table
    for angle in [0.0, PI / 2.0, PI, 3.0 * PI / 2.0] {
        let mut insert = Insert::new(
            "CHAIR",
            Vector3::new(3700.0 + 900.0 * angle.cos(), 2400.0 + 900.0 * angle.sin(), 0.0),
        );
        insert.rotation = angle - PI / 2.0;
        plan.add(EntityType::Insert(insert), "A-FURN")?;
    }
    plan.rect("A-FURN", 5900.0, T, 2900.0, 600.0)?; // kitchen counter
    plan.add(EntityType::Circle(Circle::from_coords(6600.0, 500.0, 0.0, 180.0)), "A-FURN")?;
    plan.add(EntityType::Circle(Circle::from_coords(7100.0, 500.0, 0.0, 180.0)), "A-FURN")?;
    plan.rect("A-FURN", 8000.0, 5000.0, 700.0, 1300.0)?; // shower
    plan.line("A-FURN", (8000.0, 5000.0), (8700.0, 6300.0))?;
    plan.add(
        EntityType::Ellipse(Ellipse::from_center_axes(
            Vector3::new(6300.0, 5900.0, 0.0),
            Vector3::new(0.0, 330.0, 0.0),
            0.65,
        )),
        "A-FURN",
    )?;

    // Room names and dimensions.
    plan.text("A-ANNO", "BEDROOM", 900.0, 3300.0, 260.0)?;
    plan.text("A-ANNO", "LIVING", 3000.0, 1100.0, 260.0)?;
    plan.text("A-ANNO", "KITCHEN", 6400.0, 1500.0, 260.0)?;
    plan.text("A-ANNO", "BATH", 6600.0, 4600.0, 220.0)?;
    plan.dimension((0.0, 0.0), (W, 0.0), -900.0, "9000")?;
    plan.dimension((W, 0.0), (W, H), 900.0, "6600")?;
    plan.dimension((0.0, H), (4500.0, H), 700.0, "4500")?;

    let mut title = MText::with_value(
        "{\\fArial|b1;STUDIO APARTMENT}\\PUniView sample drawing - 1:50",
        Vector3::new(0.0, -1800.0, 0.0),
    );
    title.height = 300.0;
    title.rectangle_width = 9000.0;
    plan.add(EntityType::MText(Box::new(title)), "A-ANNO")?;

    Ok(plan.doc)
}

fn main() -> Result<()> {
    let output = std::env::args_os().nth(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    std::fs::create_dir_all(&output)?;
    let doc = build()?;
    DwgWriter::write_to_file(output.join("floor-plan.dwg"), &doc)?;
    DxfWriter::new(&doc).write_to_file(output.join("floor-plan.dxf"))?;
    println!("wrote floor-plan.dwg and floor-plan.dxf to {}", output.display());
    Ok(())
}
