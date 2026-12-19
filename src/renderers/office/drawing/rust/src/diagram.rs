//! SmartArt. Office stores how a diagram looks next to what it says; a file
//! without that shows the texts in plain boxes.

use std::rc::Rc;

use uniview_opc::Node;

use crate::fill::PartLinks;
use crate::geometry::{Path, Rect};
use crate::list::List;
use crate::shape::{Drawer, Placing};
use crate::text::{draw_body, Anchor, CharStyle, Look, TextAlign, TextBody};
use crate::theme::Slot;
use crate::Color;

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

    /// One box below the other with the texts of the diagram.
    fn plain_diagram(&mut self, list: &mut List, data: Node, (width, height): (f32, f32)) {
        let points = data.child("ptLst").into_iter().flat_map(|points| points.all("pt"));
        let texts: Vec<String> = points
            .filter(|point| matches!(point.attr("type"), None | Some("node" | "asst")))
            .map(|point| point.descendants().filter(|n| n.name() == "t" && n.child("p").is_none()).map(|t| t.text()).collect())
            .filter(|text: &String| !text.trim().is_empty())
            .take(50)
            .collect();
        let step = height / texts.len().max(1) as f32;
        let gap = step * 0.1;
        let style = CharStyle {
            latin: self.look.colors.theme.minor.latin.as_str().into(),
            size: (step * 0.35).clamp(6.0, 20.0),
            fill: Color::WHITE.into(),
            ..CharStyle::default()
        };
        let style = Rc::new(style);
        for (i, text) in texts.iter().enumerate() {
            let rect = Rect::new(0.0, step * i as f32 + gap / 2.0, width, step - gap);
            let color = self.look.colors.theme.color(Slot::Accent1);
            list.fill(&Path::round_rect(rect, gap.min(8.0)), &color.into(), Default::default());
            let body = TextBody { anchor: Anchor::Middle, ..TextBody::plain(text, style.clone(), TextAlign::Center) };
            draw_body(&body, list, self.fonts, rect);
        }
    }
}
