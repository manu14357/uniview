//! Styles and what they come to when all that they are based on is added up.

use crate::lists::Lists;
use crate::props::{merge_tabs, CellProps, ParaProps, RowProps, RunProps, TabStop, TableProps, ThemeFont};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// The fonts that the theme names.
pub type ThemeFonts = HashMap<ThemeFont, Rc<str>>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StyleKind {
    #[default]
    Paragraph,
    Character,
    Table,
    List,
}

/// Parts of a table that a style may treat differently, weakest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TablePart {
    WholeTable,
    OddColumns,
    EvenColumns,
    OddRows,
    EvenRows,
    FirstRow,
    LastRow,
    FirstColumn,
    LastColumn,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Debug, Default)]
pub struct PartProps {
    pub para: ParaProps,
    pub tabs: Vec<TabStop>,
    pub run: RunProps,
    pub table: TableProps,
    pub cell: CellProps,
    pub row: RowProps,
}

impl PartProps {
    pub fn over(&mut self, top: &PartProps) {
        self.para.over_para(&top.para);
        merge_tabs(&mut self.tabs, &top.tabs);
        self.run.over(&top.run);
        self.table.over(&top.table);
        self.cell.over(&top.cell);
        self.row.over(&top.row);
    }
}

#[derive(Clone, Debug, Default)]
pub struct Style {
    pub kind: StyleKind,
    pub name: Rc<str>,
    pub based_on: Option<Rc<str>>,
    /// What the style says itself.
    pub own: PartProps,
    pub parts: Vec<(TablePart, PartProps)>,
}

/// A style with all it is based on.
#[derive(Clone, Debug, Default)]
pub struct Resolved {
    pub props: PartProps,
    pub parts: Vec<(TablePart, PartProps)>,
}

#[derive(Debug, Default)]
pub struct Styles {
    pub all: HashMap<Rc<str>, Style>,
    pub default_run: RunProps,
    pub default_para: ParaProps,
    pub default_tabs: Vec<TabStop>,
    /// Style of paragraphs, text and tables that name none.
    pub paragraph: Option<Rc<str>>,
    pub character: Option<Rc<str>>,
    pub table: Option<Rc<str>>,
    resolved: RefCell<HashMap<Rc<str>, Rc<Resolved>>>,
}

/// Longer chains are circles.
const MAX_CHAIN: usize = 64;

impl Styles {
    /// What the style and its ancestors say. Unknown styles say nothing.
    pub fn resolve(&self, id: &str, lists: &Lists) -> Rc<Resolved> {
        if let Some(found) = self.resolved.borrow().get(id) {
            return found.clone();
        }
        let mut chain = Vec::new();
        let mut next = self.all.get_key_value(id);
        while let Some((id, style)) = next {
            if chain.len() > MAX_CHAIN || chain.iter().any(|(seen, _): &(&Rc<str>, _)| *seen == id) {
                break;
            }
            chain.push((id, style));
            next = style.based_on.as_ref().and_then(|base| self.all.get_key_value(base));
        }
        let mut all = Resolved::default();
        for (id, style) in chain.into_iter().rev() {
            // A list's indents go below those of the style that names the list.
            if let Some(list) = style.own.para.list {
                let inherited = all.props.para.list.unwrap_or_default();
                let number = list.number.or(inherited.number).filter(|n| *n > 0);
                let level = list.level.or_else(|| lists.level_of_style(number?, id)).or(inherited.level);
                if let Some(level) = number.and_then(|number| lists.level(number, level.unwrap_or(0))) {
                    all.props.para.over_para(&level.para);
                    merge_tabs(&mut all.props.tabs, &level.tabs);
                }
                all.props.over(&style.own);
                all.props.para.list = Some(crate::props::ListRef { number: list.number.or(inherited.number), level });
            } else {
                all.props.over(&style.own);
            }
            for (part, props) in &style.parts {
                match all.parts.iter_mut().find(|(known, _)| known == part) {
                    Some((_, below)) => below.over(props),
                    None => all.parts.push((*part, props.clone())),
                }
            }
        }
        all.parts.sort_by_key(|(part, _)| *part);
        let all = Rc::new(all);
        self.resolved.borrow_mut().insert(id.into(), all.clone());
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lists::{Definition, Level, List};
    use crate::props::ListRef;

    fn style(based_on: Option<&str>, para: ParaProps) -> Style {
        Style { based_on: based_on.map(Rc::from), own: PartProps { para, ..PartProps::default() }, ..Style::default() }
    }

    #[test]
    fn styles_add_up_along_their_chain() {
        let mut styles = Styles::default();
        let indent = |start| ParaProps { indent_start: Some(start), ..ParaProps::default() };
        styles.all.insert("a".into(), style(None, ParaProps { space_after: Some(8.0), ..indent(10.0) }));
        styles.all.insert("b".into(), style(Some("a"), indent(20.0)));
        let b = styles.resolve("b", &Lists::default());
        assert_eq!((b.props.para.indent_start, b.props.para.space_after), (Some(20.0), Some(8.0)));
        assert_eq!(styles.resolve("missing", &Lists::default()).props.para, ParaProps::default());
    }

    #[test]
    fn circles_end() {
        let mut styles = Styles::default();
        styles.all.insert("a".into(), style(Some("b"), ParaProps::default()));
        styles.all.insert("b".into(), style(Some("a"), ParaProps { keep_next: Some(true), ..ParaProps::default() }));
        assert_eq!(styles.resolve("a", &Lists::default()).props.para.keep_next, Some(true));
    }

    #[test]
    fn the_indent_of_a_list_is_weaker_than_that_of_its_style() {
        let indent = |start| ParaProps { indent_start: Some(start), ..ParaProps::default() };
        let mut lists = Lists::default();
        let level = Level { para: indent(36.0), style: Some("item".into()), ..Level::default() };
        lists.definitions.insert(0, Definition { levels: vec![level], ..Definition::default() });
        lists.lists.insert(1, List::default());
        let list = Some(ListRef { number: Some(1), level: None });
        let mut styles = Styles::default();
        styles.all.insert("base".into(), style(None, indent(5.0)));
        styles.all.insert("item".into(), style(Some("base"), ParaProps { list, ..ParaProps::default() }));
        styles.all.insert("own".into(), style(Some("base"), ParaProps { list, ..indent(7.0) }));
        let resolved = |id| styles.resolve(id, &lists).props.para.clone();
        assert_eq!(resolved("item").indent_start, Some(36.0));
        assert_eq!(resolved("item").list.unwrap().level, Some(0));
        assert_eq!(resolved("own").indent_start, Some(7.0));
    }
}
