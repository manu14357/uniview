//! SmartArt. Office stores how a diagram looks next to what it says. Files of
//! PowerPoint 2007 and of some other programs do not have that: their texts are
//! shown as a list.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use uniview_opc::Node;

use crate::fill::{Fill, PartLinks};
use crate::geometry::{Path, Rect};
use crate::list::List;
use crate::shape::{Drawer, Placing};
use crate::text::{draw_body, read_body, Anchor, BulletKind, Laid, Look, ParaStyle, TextAlign, TextBody, TextLevels};
use crate::Color;

/// A text of a diagram with what belongs to it, down to the last level.
struct Entry<'n> {
    point: Node<'n>,
    inside: Vec<(usize, Node<'n>)>,
}

/// More than this cannot be read on one page.
const MOST_ENTRIES: usize = 60;
const MOST_INSIDE: usize = 200;

/// The texts of a diagram in their order, from its tree of points.
fn entries<'n>(data: Node<'n>) -> Vec<Entry<'n>> {
    let points: HashMap<&str, Node> = data
        .child("ptLst")
        .into_iter()
        .flat_map(|points| points.all("pt"))
        .filter_map(|point| Some((point.attr("modelId")?, point)))
        .collect();
    let mut below: HashMap<&str, Vec<(i64, &str)>> = HashMap::new();
    for line in data.child("cxnLst").into_iter().flat_map(|lines| lines.all("cxn")) {
        if let (None | Some("parOf"), Some(from), Some(to)) = (line.attr("type"), line.attr("srcId"), line.attr("destId")) {
            below.entry(from).or_default().push((line.int("srcOrd").unwrap_or(0), to));
        }
    }
    below.values_mut().for_each(|list| list.sort_by_key(|(order, _)| *order));
    let has_text = |point: &Node| {
        matches!(point.attr("type"), None | Some("node" | "asst"))
            && point.descendants().any(|node| node.name() == "t" && !node.text().trim().is_empty())
    };
    let root = points.iter().find(|(_, point)| point.attr("type") == Some("doc")).map(|(id, _)| *id);
    let Some(root) = root.filter(|root| below.contains_key(root)) else {
        // The tree is lost, but not the texts.
        let all = data.child("ptLst").into_iter().flat_map(|points| points.all("pt")).filter(has_text);
        return all.take(MOST_ENTRIES).map(|point| Entry { point, inside: Vec::new() }).collect();
    };
    let (mut found, mut seen) = (Vec::new(), HashSet::from([root]));
    for (_, id) in below.get(root).into_iter().flatten() {
        let (Some(point), true) = (points.get(id), seen.insert(id)) else { continue };
        let mut inside = Vec::new();
        let mut waiting = vec![(0, *id)];
        while let Some((level, id)) = waiting.pop() {
            if let Some(point) = points.get(id).filter(|_| level > 0) {
                if has_text(point) && inside.len() < MOST_INSIDE {
                    inside.push((level - 1, *point));
                }
            }
            for (_, id) in below.get(id).into_iter().flatten().rev() {
                if seen.insert(id) {
                    waiting.push((level + 1, id));
                }
            }
        }
        if (has_text(point) || !inside.is_empty()) && found.len() < MOST_ENTRIES {
            found.push(Entry { point: *point, inside });
        }
    }
    found
}

/// One line of the list: a heading, and what belongs to it in a lighter box.
struct Row {
    head: (TextBody, Fill),
    tail: Option<(TextBody, Fill)>,
}

impl<'a> Drawer<'a, '_> {
    /// Draw what `dgm:relIds` names.
    pub(crate) fn diagram(&mut self, list: &mut List, ids: Node<'a>, place: &Placing) {
        let links = self.look.links;
        let data = ids.rel("dm").and_then(|id| links.rels.part(id)).and_then(|part| links.package.tree(part));
        let data = data.as_ref().and_then(|data| data.root());
        let stored = data.and_then(|data| {
            let id = data.descendants().find(|node| node.name() == "dataModelExt")?.attr("relId")?;
            links.rels.part(id)
        });
        let name = stored.or_else(|| links.rels.first("diagramDrawing")?.part());
        let drawing = name.and_then(|name| Some((links.package.tree(name)?, links.package.rels(name))));
        list.scope(|list| {
            list.transform(place.matrix());
            let size = (place.rect.width, place.rect.height);
            let shapes = drawing.as_ref().and_then(|(tree, rels)| Some((tree.root()?.child("spTree")?, rels)));
            let Some((shapes, rels)) = shapes.filter(|(shapes, _)| shapes.child("sp").is_some()) else {
                if let Some(data) = data {
                    self.plain_diagram(list, data, size);
                }
                return;
            };
            let links = PartLinks { rels, ..links };
            let mut drawer = Drawer {
                look: Look { links, ..self.look },
                fonts: &mut *self.fonts,
                levels: self.levels.clone(),
                inherit: &|_| None,
                placeholders: true,
                table_styles: None,
                background: None,
            };
            drawer.draw(list, shapes);
        });
    }

    /// One box below the other with the texts of the diagram, all of them as
    /// large as fits.
    fn plain_diagram(&mut self, list: &mut List, data: Node, (width, height): (f32, f32)) {
        let mut rows: Vec<Row> = entries(data).iter().map(|entry| self.row(entry)).collect();
        if rows.is_empty() || width < 1.0 || height < 1.0 {
            return;
        }
        let gap = (height / rows.len() as f32 * 0.1).min(8.0);
        let side = if rows.iter().any(|row| row.tail.is_some()) { width * 0.36 } else { width };
        let room = height - gap * (rows.len() - 1) as f32;
        let mut needs = Vec::new();
        for scale in [1.0, 0.9, 0.8, 0.7, 0.6, 0.5, 0.45, 0.4, 0.35, 0.3, 0.25, 0.2] {
            needs.clear();
            for row in &mut rows {
                let mut need = 0.0f32;
                for (body, width) in [(Some(&mut row.head.0), side), (row.tail.as_mut().map(|tail| &mut tail.0), width - side)] {
                    let Some(body) = body else { continue };
                    body.font_scale = scale;
                    let [left, top, right, bottom] = body.insets;
                    need = need.max(Laid::new(body, self.fonts, width - left - right, f32::INFINITY).height + top + bottom);
                }
                needs.push(need);
            }
            if needs.iter().sum::<f32>() <= room {
                break;
            }
        }
        // What is left over is shared; what is missing is missing everywhere.
        let total: f32 = needs.iter().sum();
        let (spare, squeeze) = ((room - total).max(0.0) / rows.len() as f32, (room / total.max(1.0)).min(1.0));
        let mut y = 0.0;
        for (row, need) in rows.iter().zip(&needs) {
            let tall = need * squeeze + spare;
            let head = Rect::new(0.0, y, if row.tail.is_some() { side } else { width }, tall);
            let tail = row.tail.iter().map(|tail| (tail, Rect::new(side, y, width - side, tall)));
            for ((body, fill), rect) in [(&row.head, head)].into_iter().chain(tail) {
                self.fill(list, &Path::round_rect(rect, gap.min(tall * 0.2)), rect, fill);
                draw_body(body, list, self.fonts, rect);
            }
            y += tall + gap;
        }
    }

    fn row(&self, entry: &Entry) -> Row {
        let look = &self.look;
        let accent = look.colors.named("accent1").unwrap_or(Color::BLACK);
        let levels = |color: &str, usual: Color, align: TextAlign| {
            let color = look.colors.named(color).unwrap_or(usual);
            let mut levels = TextLevels::plain(&look.colors.theme.minor.latin, 20.0, color);
            for (i, (para, _)) in levels.0.iter_mut().enumerate() {
                let para = Rc::make_mut(para);
                para.align = align;
                if align == TextAlign::Left {
                    let step = 14.0;
                    *para = ParaStyle { left: step * (i + 1) as f32, indent: -step, bullet: BulletKind::Char("•".into()), ..para.clone() };
                }
            }
            levels
        };
        let fill = |point: Node, usual: Color| {
            let own = point.child("spPr").and_then(|own| Fill::inside(own, &look.colors, &look.links));
            own.filter(|fill| !matches!(fill, Fill::None | Fill::Group)).unwrap_or(Fill::Solid(usual))
        };
        let body = |point: Node, levels: &TextLevels| point.child("t").map(|text| read_body(text, &[], levels, look)).unwrap_or_default();
        let boxed = |body: TextBody| TextBody { anchor: Anchor::Middle, insets: [8.0, 3.0, 8.0, 3.0], ..body };
        let head = boxed(body(entry.point, &levels("lt1", Color::WHITE, TextAlign::Center)));
        let tail = entry.inside.first().map(|(_, first)| {
            let all = levels("dk1", Color::BLACK, TextAlign::Left);
            let paragraphs = entry.inside.iter().flat_map(|(level, point)| {
                let own = TextLevels(std::array::from_fn(|i| all.0[(i + level).min(8)].clone()));
                body(*point, &own).paragraphs
            });
            (boxed(TextBody { paragraphs: paragraphs.collect(), ..TextBody::default() }), fill(*first, accent.mix(Color::WHITE, 0.8)))
        });
        match tail {
            // A heading without words would be an empty box.
            Some(tail) if head.is_empty() => Row { head: tail, tail: None },
            tail => Row { head: (head, fill(entry.point, accent)), tail },
        }
    }
}
