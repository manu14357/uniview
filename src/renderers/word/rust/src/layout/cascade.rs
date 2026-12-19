//! What styles, lists and direct properties come to for a paragraph.

use crate::document::{list_of, Document};
use crate::model::Paragraph;
use crate::props::{merge_tabs, ParaProps, RunProps, TabStop};
use crate::styles::PartProps;
use std::collections::HashMap;
use std::rc::Rc;

/// The properties that all text of a paragraph starts from.
#[derive(Debug)]
pub struct Base {
    pub para: ParaProps,
    pub tabs: Vec<TabStop>,
    pub run: RunProps,
}

/// Remembers what was worked out: most paragraphs of a document share a few styles.
#[derive(Default)]
pub struct Cascade {
    /// By paragraph style and the part of the table style around it.
    bases: HashMap<(Rc<str>, usize), Rc<Base>>,
    /// Keeps the parts alive whose addresses are in the keys.
    tables: Vec<Rc<PartProps>>,
}

impl Cascade {
    /// Properties from the paragraph's style, and from its table's style below that.
    fn base(&mut self, document: &Document, paragraph: &Paragraph, table: Option<&Rc<PartProps>>) -> Rc<Base> {
        let styles = &document.styles;
        let style = paragraph.style.clone().filter(|id| styles.all.contains_key(id)).or_else(|| styles.paragraph.clone());
        let key = (style.unwrap_or_default(), table.map_or(0, |table| Rc::as_ptr(table) as usize));
        if let Some(base) = self.bases.get(&key) {
            return base.clone();
        }
        let mut base = Base {
            para: styles.default_para.clone(),
            tabs: styles.default_tabs.clone(),
            run: styles.default_run.clone(),
        };
        if let Some(table) = table {
            base.para.over_para(&table.para);
            merge_tabs(&mut base.tabs, &table.tabs);
            base.run.over(&table.run);
            self.tables.push(table.clone());
        }
        let style = styles.resolve(&key.0, &document.lists);
        base.para.over_para(&style.props.para);
        merge_tabs(&mut base.tabs, &style.props.tabs);
        base.run.over(&style.props.run);
        let base = Rc::new(base);
        self.bases.insert(key, base.clone());
        base
    }

    /// Everything that counts for the paragraph.
    pub fn paragraph(&mut self, document: &Document, p: &Paragraph, table: Option<&Rc<PartProps>>) -> Rc<Base> {
        let base = self.base(document, p, table);
        if p.props == ParaProps::default() && p.tabs.is_empty() {
            return base;
        }
        let (mut para, mut tabs) = (base.para.clone(), base.tabs.clone());
        if p.props.list.is_some() {
            let list = list_of(p, &document.styles, &document.lists);
            match list.and_then(|(number, level)| document.lists.level(number, level)) {
                Some(level) => {
                    para.over_para(&level.para);
                    merge_tabs(&mut tabs, &level.tabs);
                }
                // Taken out of the list of its style: the list's indents go too.
                None if para.list.and_then(|list| list.number).is_some_and(|number| number > 0) => {
                    (para.indent_start, para.first_line) = (None, None);
                }
                None => {}
            }
        }
        para.over_para(&p.props);
        merge_tabs(&mut tabs, &p.tabs);
        Rc::new(Base { para, tabs, run: base.run.clone() })
    }
}

/// Properties of a run in a paragraph with this base.
pub fn run(document: &Document, base: &RunProps, own: &RunProps) -> RunProps {
    let mut all = base.clone();
    if let Some(style) = &own.style {
        all.over_style(&document.styles.resolve(style, &document.lists).props.run);
    }
    all.over(own);
    all
}
