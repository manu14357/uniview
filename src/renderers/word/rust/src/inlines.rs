//! Collects the content of paragraphs of files that are read from start to end,
//! with the fields in it.

use crate::fields::{FieldKind, Fields};
use crate::model::{Content, Inline, Links};
use crate::props::RunProps;
use std::rc::Rc;

#[derive(Default)]
pub struct Inlines {
    pub out: Vec<Inline>,
    pub fields: Fields,
    /// Text that was not put out yet: files give it in small pieces.
    text: String,
    text_props: Option<(Rc<RunProps>, u32)>,
}

impl Inlines {
    pub fn text(&mut self, text: &str, props: &Rc<RunProps>) {
        self.fields.instruction(text);
        if text.is_empty() || !self.shows(props) {
            return;
        }
        let link = self.fields.link();
        let goes_on = self.text_props.as_ref().is_some_and(|(before, l)| Rc::ptr_eq(before, props) && *l == link);
        if !goes_on {
            self.flush();
            self.text_props = Some((props.clone(), link));
        }
        self.text.push_str(text);
    }

    pub fn push(&mut self, content: Content, props: &Rc<RunProps>) {
        if self.shows(props) {
            let link = self.fields.link();
            self.put(content, props.clone(), link);
        }
    }

    pub fn begin_field(&mut self, props: &Rc<RunProps>) {
        self.fields.begin();
        self.fields.props(props.clone());
    }

    pub fn end_field(&mut self) {
        let link = self.fields.link();
        if let Some((kind, props)) = self.fields.end() {
            match kind {
                FieldKind::Value(field) => self.put(Content::Field(field), props, link),
                FieldKind::Checkbox(checked) => {
                    self.put(Content::Text(if checked { "☒" } else { "☐" }.into()), props, link);
                }
                FieldKind::Choice(text) => self.put(Content::Text(text), props, link),
                _ => {}
            }
        }
    }

    /// Nothing was collected since the last paragraph.
    pub fn is_empty(&self) -> bool {
        self.out.is_empty() && self.text.is_empty()
    }

    /// What was collected, for a paragraph that ends here.
    pub fn take(&mut self) -> Vec<Inline> {
        self.flush();
        std::mem::take(&mut self.out)
    }

    pub fn separate_field(&mut self, links: &mut Links) {
        self.fields.separate(links);
    }

    /// Whether content is shown as it is. The result of some fields is worked
    /// out here, and put out instead of the stored one.
    fn shows(&mut self, props: &Rc<RunProps>) -> bool {
        match self.fields.result(props) {
            None => true,
            Some(None) => false,
            Some(Some((field, props))) => {
                let link = self.fields.link();
                self.put(Content::Field(field), props, link);
                false
            }
        }
    }

    fn put(&mut self, content: Content, props: Rc<RunProps>, link: u32) {
        self.flush();
        self.out.push(Inline { props, content, link });
    }

    fn flush(&mut self) {
        if let Some((props, link)) = self.text_props.take() {
            self.out.push(Inline { props, content: Content::Text(std::mem::take(&mut self.text).into()), link });
        }
    }
}
