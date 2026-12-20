//! Follows the file word by word. Groups in braces bring back, at their end,
//! what was before them; some stand for something else than text.

use super::border::{self, Line, Place, Side};
use super::heads::{ColorDraft, FontDraft, ListDraft, Sign};
use super::look::{ParaLook, SectionLook, Tables, TextLook};
use super::row::RowDraft;
use super::shapes::{Draft, Picture};
use super::token::{Token, Tokens};
use super::{Parts, Rtf};
use crate::document::{join_deleted, Document};
use crate::inlines::Inlines;
use crate::model::*;
use crate::numbers::format_of_code;
use crate::old::OldPictures;
use crate::props::{Border, RunProps};
use crate::rows::Builder;
use std::collections::HashMap;
use std::rc::Rc;
use uniview_cfb::text::decode_code_page;
use uniview_drawing::data::Data;

/// Groups inside groups; what is deeper counts as part of the last one.
const DEEPEST_GROUP: usize = 1000;
/// Texts inside texts: boxes in boxes, notes in boxes.
const DEEPEST_TEXT: usize = 6;
/// Shapes inside groups of shapes.
const DEEPEST_SHAPE: usize = 30;
/// Letters of a name or a property.
const LONGEST_WORDS: usize = 4 << 20;

/// What the text of a group is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Goal {
    Text,
    /// What a field does.
    Instruction,
    Skip,
    Fonts,
    Colors,
    Lists,
    Overrides,
    LevelText,
    /// Kept for the end of the group.
    Words,
    Picture,
    Shape,
    Form,
    Info,
    /// What a row of a table inside a table looks like.
    InnerRow,
}

/// What happens when a group ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Fonts,
    Level,
    OverrideLevel,
    Title,
    Author,
    Bookmark,
    Field,
    Form,
    FormItem,
    Picture,
    Shape,
    PropertyName,
    PropertyValue,
    ShapeText,
    Background,
    Story(StoryPlace),
    Note,
}

/// A header or footer, and the pages it is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct StoryPlace {
    is_footer: bool,
    pages: Pages,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pages {
    All,
    Odd,
    First,
    Even,
}

#[derive(Clone)]
struct Group {
    look: Rc<TextLook>,
    /// The properties of `look`, which texts share.
    props: Option<Rc<RunProps>>,
    para: Rc<ParaLook>,
    goal: Goal,
    end: Option<End>,
    /// Letters that stand for one of Unicode, for programs that do not know it.
    stand_ins: u32,
    /// What a text is that comes twice, the second time in Unicode.
    twice: Option<Goal>,
}

/// A text of its own: the body, a header, a note or a text box.
#[derive(Default)]
struct Flow {
    inlines: Inlines,
    tables: Builder,
    row: RowDraft,
    inner_row: RowDraft,
    place: Place,
    line: Line,
    /// The text before had the mark of a note that Word numbers.
    note_mark: Option<Rc<RunProps>>,
    is_note: bool,
    is_endnote: bool,
}

/// A field of a form.
#[derive(Default)]
struct Form {
    kind: i32,
    result: Option<i32>,
    usual: i32,
    items: Vec<String>,
}

pub struct Reader<'a> {
    bytes: &'a [u8],
    groups: Vec<Group>,
    /// Groups that are open but too deep to be followed.
    too_deep: usize,
    /// The next word may be skipped with its group if it is not known.
    is_optional: bool,
    /// Letters left out after one of Unicode.
    to_skip: u32,
    /// Letters of one byte or two, which the next ones may complete.
    letters: Vec<u8>,
    high_surrogate: Option<u16>,
    flows: Vec<Flow>,
    code_page: u16,
    default_font: i32,
    tables: Tables,
    font: FontDraft,
    color: ColorDraft,
    lists: ListDraft,
    words: String,
    property: String,
    form: Form,
    shapes: Vec<Draft>,
    /// Those that are being read, with the property of a shape they belong to.
    pictures: Vec<(Picture, Option<String>)>,
    /// The picture came in a form that every program knows, too.
    has_new_picture: bool,
    is_background: bool,
    page: Section,
    section: SectionLook,
    sections: Vec<Section>,
    settings: Settings,
    widow_control: bool,
    links: Links,
    stories: HashMap<Rc<str>, Vec<Block>>,
    notes: HashMap<(NoteKind, i32), Vec<Block>>,
    /// The bytes of all pictures.
    data: Vec<u8>,
    title: String,
    author: String,
    saved_pages: Option<u32>,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        let mut page = Section::default();
        (page.margins.left, page.margins.right) = (90.0, 90.0);
        (page.borders.first_page, page.borders.other_pages) = (true, true);
        let tables = Tables::default();
        let group = Group {
            look: Rc::new(TextLook::plain(0, &tables)),
            props: None,
            para: Rc::default(),
            goal: Goal::Text,
            end: None,
            stand_ins: 1,
            twice: None,
        };
        let settings = Settings {
            no_html_spacing: true,
            endnote_format: NoteFormat { format: Some(NumberFormat::Decimal), ..NoteFormat::default() },
            ..Settings::default()
        };
        Reader {
            bytes,
            groups: vec![group],
            too_deep: 0,
            is_optional: false,
            to_skip: 0,
            letters: Vec::new(),
            high_surrogate: None,
            flows: vec![Flow::default()],
            code_page: 1252,
            default_font: 0,
            tables,
            font: FontDraft::default(),
            color: ColorDraft::default(),
            lists: ListDraft::default(),
            words: String::new(),
            property: String::new(),
            form: Form::default(),
            shapes: Vec::new(),
            pictures: Vec::new(),
            has_new_picture: false,
            is_background: false,
            section: SectionLook::new(&page),
            page,
            sections: Vec::new(),
            settings,
            widow_control: false,
            links: Links::default(),
            stories: HashMap::new(),
            notes: HashMap::new(),
            data: Vec::new(),
            title: String::new(),
            author: String::new(),
            saved_pages: None,
        }
    }

    pub fn read(mut self) -> Rtf {
        let bytes = self.bytes;
        for token in Tokens::new(bytes) {
            self.token(token);
            // What follows the last brace is not part of the text.
            if token == Token::Close && self.groups.len() == 1 {
                break;
            }
        }
        self.flush();
        while self.groups.len() > 1 {
            self.close();
        }
        self.finish()
    }

    /// The group that is open. There is always one.
    fn group(&mut self) -> &mut Group {
        let last = self.groups.len() - 1;
        &mut self.groups[last]
    }

    fn goal(&self) -> Goal {
        self.groups.last().map_or(Goal::Skip, |group| group.goal)
    }

    fn flow(&mut self) -> &mut Flow {
        let last = self.flows.len() - 1;
        &mut self.flows[last]
    }

    fn token(&mut self, token: Token) {
        match token {
            Token::Byte(_) | Token::Sign(_) if self.to_skip > 0 => self.to_skip -= 1,
            // A dash or quote may also stand in for the letter.
            Token::Word(name, _) if self.to_skip > 0 && letter_of(name).is_some() => self.to_skip -= 1,
            Token::Byte(byte) => self.letters(&[byte]),
            Token::Text(text) => {
                let skipped = text.len().min(self.to_skip as usize);
                self.to_skip -= skipped as u32;
                self.letters(&text[skipped..]);
            }
            Token::Binary(bytes) => {
                if let (Goal::Picture, Some((picture, _))) = (self.goal(), self.pictures.last_mut()) {
                    picture.binary(bytes);
                }
            }
            Token::Word("u", Some(code)) => {
                self.flush_letters();
                self.unit(code as u16);
                self.to_skip = self.group().stand_ins;
            }
            Token::Sign(sign @ (b'\\' | b'{' | b'}')) => self.letters(&[sign]),
            _ => {
                self.flush();
                self.to_skip = 0;
                match token {
                    Token::Open => self.open(),
                    Token::Close => self.close(),
                    Token::Word(name, number) => self.word(name, number),
                    Token::Sign(sign) => self.sign(sign),
                    _ => {}
                }
            }
        }
    }

    fn open(&mut self) {
        self.is_optional = false;
        if self.groups.len() >= DEEPEST_GROUP {
            self.too_deep += 1;
            return;
        }
        let group = Group { end: None, ..self.group().clone() };
        self.groups.push(group);
    }

    fn close(&mut self) {
        self.is_optional = false;
        if self.too_deep > 0 {
            self.too_deep -= 1;
            return;
        }
        if self.groups.len() < 2 {
            return;
        }
        let Some(group) = self.groups.pop() else { return };
        if let Some(end) = group.end {
            self.end(end, &group);
        }
    }

    // Letters

    /// Letters of one byte, or halves of those with two.
    fn letters(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        self.high_surrogate = None;
        match self.goal() {
            Goal::Picture => {
                if let Some((picture, _)) = self.pictures.last_mut() {
                    picture.digits(bytes);
                }
            }
            Goal::Fonts => self.font.text(bytes, &mut self.tables),
            Goal::Colors => self.color.text(bytes, &mut self.tables),
            Goal::LevelText => bytes.iter().for_each(|byte| self.lists.sign(Sign::Byte(*byte))),
            Goal::Text | Goal::Instruction | Goal::Words => self.letters.extend(bytes),
            _ => {}
        }
    }

    /// A unit of UTF-16.
    fn unit(&mut self, unit: u16) {
        let high = self.high_surrogate.take();
        let letter = match unit {
            0xD800..=0xDBFF => {
                self.high_surrogate = Some(unit);
                return;
            }
            0xDC00..=0xDFFF => high.and_then(|high| char::decode_utf16([high, unit]).next()?.ok()),
            _ => char::from_u32(u32::from(unit)),
        };
        if let Some(letter) = letter {
            self.letter(letter);
        }
    }

    fn letter(&mut self, letter: char) {
        match self.goal() {
            Goal::LevelText => self.lists.sign(Sign::Letter(letter)),
            Goal::Fonts => self.font.letter(letter),
            Goal::Text if matches!(letter, '\u{F020}'..='\u{F0FF}') => match self.symbol_font() {
                Some(font) => self.push(Content::Symbol(font, letter)),
                None => self.text(letter.encode_utf8(&mut [0; 4])),
            },
            _ => self.text(letter.encode_utf8(&mut [0; 4])),
        }
    }

    fn flush(&mut self) {
        self.flush_letters();
        self.high_surrogate = None;
    }

    fn flush_letters(&mut self) {
        if self.letters.is_empty() {
            return;
        }
        let mut letters = std::mem::take(&mut self.letters);
        let mut code_page = self.code_page;
        if self.goal() == Goal::Text {
            if let Some(font) = self.symbol_font() {
                for letter in letters.iter().map(|byte| char::from_u32(0xF000 + u32::from(*byte)).unwrap_or(' ')) {
                    match letter {
                        // Lines break at these.
                        '\u{F020}' => self.text(" "),
                        '\u{F021}'.. => self.push(Content::Symbol(font.clone(), letter)),
                        _ => {}
                    }
                }
                return;
            }
            let font = self.group().look.font_of_letters();
            code_page = self.tables.fonts.get(&font).and_then(|font| font.code_page).unwrap_or(code_page);
        }
        if letters.is_ascii() {
            letters.retain(|letter| *letter >= 0x20);
            self.text(std::str::from_utf8(&letters).unwrap_or_default());
        } else {
            self.text(&decode_code_page(&letters, code_page));
        }
    }

    /// The font at this place, if its letters are signs.
    fn symbol_font(&mut self) -> Option<Rc<str>> {
        let font = self.group().look.font_of_letters();
        self.tables.fonts.get(&font).filter(|font| font.is_symbol).map(|font| font.name.clone())
    }

    fn text(&mut self, text: &str) {
        match self.goal() {
            Goal::Words if self.words.len() < LONGEST_WORDS => self.words.push_str(text),
            Goal::Text | Goal::Instruction if !self.group().look.is_deleted => {
                let props = self.props();
                self.flow().inlines.text(text, &props);
            }
            _ => {}
        }
    }

    fn push(&mut self, content: Content) {
        if matches!(self.goal(), Goal::Text | Goal::Instruction) && !self.group().look.is_deleted {
            let props = self.props();
            self.flow().inlines.push(content, &props);
        }
    }

    fn props(&mut self) -> Rc<RunProps> {
        let Group { look, props, .. } = self.group();
        props.get_or_insert_with(|| Rc::new(look.props.clone())).clone()
    }

    fn sign(&mut self, sign: u8) {
        match sign {
            b'*' => self.is_optional = true,
            b'~' => self.letter('\u{A0}'),
            b'-' => self.letter('\u{AD}'),
            b'_' => self.letter('\u{2011}'),
            b'\r' | b'\n' => self.word("par", None),
            b'\t' => self.word("tab", None),
            _ => {}
        }
    }

    // Words

    fn word(&mut self, name: &str, number: Option<i32>) {
        let is_optional = std::mem::take(&mut self.is_optional);
        let group = self.group();
        if group.goal == Goal::Skip {
            if let Some(goal) = group.twice.filter(|_| name == "ud") {
                (group.goal, group.twice) = (goal, None);
            }
            return;
        }
        if name == "uc" {
            group.stand_ins = number.unwrap_or(1).clamp(0, 255) as u32;
            return;
        }
        if self.begin(name) {
            return;
        }
        if is_optional {
            self.group().goal = Goal::Skip;
            return;
        }
        match self.goal() {
            Goal::Fonts => self.font.word(name, number, &mut self.tables),
            Goal::Colors => self.color.word(name, number),
            Goal::Lists | Goal::Overrides => {
                self.lists.word(name, number);
                self.look_word(name, number);
            }
            Goal::Picture => {
                if let Some((picture, _)) = self.pictures.last_mut() {
                    picture.word(name, number);
                }
            }
            Goal::Shape => {
                if let Some(shape) = self.shapes.last_mut() {
                    shape.word(name, number);
                }
            }
            Goal::Form => match name {
                "fftype" => self.form.kind = number.unwrap_or(0),
                "ffres" => self.form.result = number,
                "ffdefres" => self.form.usual = number.unwrap_or(0),
                _ => {}
            },
            Goal::Info if name == "nofpages" => {
                self.saved_pages = number.and_then(|pages| u32::try_from(pages).ok()).filter(|pages| *pages > 0);
            }
            Goal::InnerRow => {
                if !self.line_word(name, number) {
                    self.row_word(name, number);
                }
            }
            Goal::Words => {
                if let Some(letter) = letter_of(name) {
                    self.letter(letter);
                }
            }
            Goal::Text | Goal::Instruction => self.text_word(name, number),
            _ => {}
        }
    }

    /// Words at the start of a group that say what it is. `false`: it is another word.
    fn begin(&mut self, name: &str) -> bool {
        let goal = self.goal();
        let shows = matches!(goal, Goal::Text | Goal::Instruction);
        let (goal, end) = match name {
            "fonttbl" => (Goal::Fonts, Some(End::Fonts)),
            "colortbl" => (Goal::Colors, None),
            "listtable" => (Goal::Lists, None),
            "listoverridetable" => (Goal::Overrides, None),
            "list" | "listoverride" if matches!(goal, Goal::Lists | Goal::Overrides) => {
                self.lists.begin(name);
                (goal, None)
            }
            "listlevel" if matches!(goal, Goal::Lists | Goal::Overrides) => {
                self.lists.begin(name);
                let group = self.group();
                (group.look, group.props, group.para) = (Rc::default(), None, Rc::default());
                (goal, Some(End::Level))
            }
            "lfolevel" if goal == Goal::Overrides => {
                self.lists.begin(name);
                (goal, Some(End::OverrideLevel))
            }
            "leveltext" => (Goal::LevelText, None),
            "info" => (Goal::Info, None),
            "title" if goal == Goal::Info => (Goal::Words, Some(End::Title)),
            "author" if goal == Goal::Info => (Goal::Words, Some(End::Author)),
            "field" if shows => {
                let props = self.props();
                self.flow().inlines.begin_field(&props);
                (Goal::Text, Some(End::Field))
            }
            "fldinst" if shows => {
                let props = self.props();
                self.flow().inlines.fields.props(props);
                (Goal::Instruction, None)
            }
            "fldrslt" if shows => {
                let Some(flow) = self.flows.last_mut() else { return true };
                flow.inlines.separate_field(&mut self.links);
                (Goal::Text, None)
            }
            "formfield" => {
                self.form = Form::default();
                (Goal::Form, Some(End::Form))
            }
            "ffl" if goal == Goal::Form => (Goal::Words, Some(End::FormItem)),
            "bkmkstart" if shows => (Goal::Words, Some(End::Bookmark)),
            "pict" => {
                // In the value of a property, the picture is a part of a shape.
                let property = (goal == Goal::Words).then(|| self.property.clone());
                self.pictures.push((Picture::new(), property));
                (Goal::Picture, Some(End::Picture))
            }
            "picprop" => (Goal::Shape, None),
            "shppict" => {
                self.has_new_picture = true;
                (goal, None)
            }
            "nonshppict" => (if std::mem::take(&mut self.has_new_picture) { Goal::Skip } else { goal }, None),
            "shp" | "shpgrp" if (shows || goal == Goal::Shape) && self.shapes.len() < DEEPEST_SHAPE => {
                self.shapes.push(Draft::new(name == "shpgrp"));
                (Goal::Shape, Some(End::Shape))
            }
            "shpinst" => (Goal::Shape, None),
            // Drawings of Word 6 and 95, which some programs still write.
            "do" if shows && self.shapes.len() < DEEPEST_SHAPE => {
                self.shapes.push(Draft::old());
                (Goal::Shape, Some(End::Shape))
            }
            "dptxbxtext" if goal == Goal::Shape && self.begin_flow() => (Goal::Text, Some(End::ShapeText)),
            "sn" if goal == Goal::Shape => (Goal::Words, Some(End::PropertyName)),
            "sv" if goal == Goal::Shape => (Goal::Words, Some(End::PropertyValue)),
            "shptxt" if goal == Goal::Shape && self.begin_flow() => (Goal::Text, Some(End::ShapeText)),
            "background" => {
                self.is_background = true;
                (Goal::Text, Some(End::Background))
            }
            "footnote" if shows && self.begin_flow() => {
                self.flow().is_note = true;
                (Goal::Text, Some(End::Note))
            }
            "upr" => {
                self.group().twice = Some(goal);
                (Goal::Skip, None)
            }
            "nesttableprops" if shows => (Goal::InnerRow, None),
            "listtext" if self.lists.lists.lists.is_empty() => (goal, None),
            "object" | "result" | "pntext" | "mmath" | "moMath" | "moMathPara" | "ud" => (goal, None),
            // What is not shown, or shown in another way.
            "stylesheet" | "listtext" | "levelnumbers" | "listpicture" | "listname" | "shprslt" | "shptxt" | "dptxbxtext" | "footnote"
            | "nonesttables" | "objdata" | "objclass" | "objname" | "pn" | "pntxta" | "pntxtb" | "comment" | "xe" | "tc"
            | "tcn" | "txe" | "rxe" | "revtbl" | "rsidtbl" | "filetbl" | "ftnsep" | "ftnsepc" | "ftncn" | "aftnsep"
            | "aftnsepc" | "aftncn" | "private" | "template" | "do" => (Goal::Skip, None),
            // The properties of formulas, whose letters are shown as text.
            _ if name.starts_with('m') && name.ends_with("Pr") => (Goal::Skip, None),
            _ => {
                let Some(place) = story_place(name) else { return false };
                // Headers inside of headers are nonsense.
                if !shows || self.flows.len() > 1 || !self.begin_flow() {
                    (Goal::Skip, None)
                } else {
                    (Goal::Text, Some(End::Story(place)))
                }
            }
        };
        if goal == Goal::Words {
            self.words.clear();
        }
        let group = self.group();
        group.goal = goal;
        if end.is_some() {
            group.end = end;
        }
        true
    }

    fn begin_flow(&mut self) -> bool {
        // One group ends one text only.
        if self.flows.len() > DEEPEST_TEXT || self.group().end.is_some() {
            return false;
        }
        self.flows.push(Flow::default());
        let look = Rc::new(TextLook::plain(self.default_font, &self.tables));
        let group = self.group();
        (group.look, group.props, group.para) = (look, None, Rc::default());
        true
    }

    fn end(&mut self, end: End, group: &Group) {
        match end {
            End::Fonts => {
                let look = Rc::new(TextLook::plain(self.default_font, &self.tables));
                for group in &mut self.groups {
                    (group.look, group.props) = (look.clone(), None);
                }
            }
            End::Level => {
                let is_override = group.goal == Goal::Overrides;
                self.lists.end_level(&group.look, &group.para, &self.tables, self.code_page, is_override);
            }
            End::OverrideLevel => self.lists.end_override_level(),
            End::Title => self.title = std::mem::take(&mut self.words),
            End::Author => self.author = std::mem::take(&mut self.words),
            End::Bookmark => {
                let name = std::mem::take(&mut self.words);
                self.push(Content::Bookmark(name.trim().into()));
            }
            End::Field => self.flow().inlines.end_field(),
            End::FormItem => {
                let item = std::mem::take(&mut self.words);
                if self.form.items.len() < 1000 {
                    self.form.items.push(item);
                }
            }
            End::Form => {
                let Form { kind, result, usual, mut items } = std::mem::take(&mut self.form);
                // 25 stands for what was there at first.
                let result = result.filter(|result| *result != 25).unwrap_or(usual);
                let fields = &mut self.flow().inlines.fields;
                match kind {
                    1 => fields.checked(result == 1),
                    2 if usize::try_from(result).is_ok_and(|at| at < items.len()) => {
                        fields.chosen(items.swap_remove(result as usize));
                    }
                    _ => {}
                }
            }
            End::Picture => self.end_picture(),
            End::PropertyName => self.property = std::mem::take(&mut self.words).trim().to_string(),
            End::PropertyValue => {
                let value = std::mem::take(&mut self.words);
                // The properties of a picture are inside of it.
                let shape = match self.pictures.last_mut() {
                    Some((picture, _)) => Some(&mut picture.draft),
                    None => self.shapes.last_mut(),
                };
                if let Some(shape) = shape {
                    shape.property(&self.property, &value);
                }
            }
            End::Shape => self.end_shape(),
            End::ShapeText => {
                let blocks = self.end_flow();
                if let Some(shape) = self.shapes.last_mut() {
                    shape.text = Some(Rc::new(blocks));
                }
            }
            End::Background => self.is_background = false,
            End::Story(place) => {
                let blocks = self.end_flow();
                let name: Rc<str> = self.stories.len().to_string().into();
                self.stories.insert(name.clone(), blocks);
                let section = &mut self.section.section;
                let furniture = if place.is_footer { &mut section.footers } else { &mut section.headers };
                match place.pages {
                    Pages::All => (furniture.default, furniture.even) = (Some(name.clone()), Some(name)),
                    Pages::Odd => furniture.default = Some(name),
                    Pages::First => furniture.first = Some(name),
                    Pages::Even => furniture.even = Some(name),
                }
            }
            End::Note => {
                let kind = if self.flow().is_endnote { NoteKind::Endnote } else { NoteKind::Footnote };
                let blocks = self.end_flow();
                let id = self.notes.len() as i32;
                self.notes.insert((kind, id), blocks);
                let mark = self.flow().note_mark.take();
                let content = Content::Note { kind, id, custom: mark.is_none() };
                match mark {
                    Some(props) => self.flow().inlines.push(content, &props),
                    None => self.push(content),
                }
            }
        }
    }

    fn end_picture(&mut self) {
        let Some((mut picture, property)) = self.pictures.pop() else { return };
        if let Some(property) = property {
            if let Some((shape, record)) = self.shapes.last_mut().zip(picture.record()) {
                shape.picture(&property, record);
            }
            return;
        }
        if !matches!(self.goal(), Goal::Text | Goal::Instruction) {
            return;
        }
        if let Some(drawing) = picture.rule().or_else(|| picture.drawing(&mut self.data)) {
            self.push(Content::Drawing(Rc::new(drawing)));
        }
    }

    fn end_shape(&mut self) {
        let Some(shape) = self.shapes.pop() else { return };
        if self.is_background {
            self.settings.background = shape.fill();
        } else if self.goal() == Goal::Shape {
            if let Some(group) = self.shapes.last_mut() {
                group.children.push(shape);
            }
        } else if let Some(anchor) = shape.anchor(&mut self.data) {
            self.push(Content::Anchor(Rc::new(anchor)));
        }
    }

    /// The last text is complete, also if its last paragraph has no end.
    fn end_flow(&mut self) -> Vec<Block> {
        let has_rest = !self.flow().inlines.is_empty();
        if has_rest || self.flow().tables.is_empty() {
            self.paragraph(None, false);
        }
        let mut blocks = self.flow().tables.finish();
        if self.flows.len() > 1 {
            self.flows.pop();
        }
        join_deleted(&mut blocks);
        blocks
    }

    // Paragraphs, tables and sections

    fn text_word(&mut self, name: &str, number: Option<i32>) {
        if let Some(letter) = letter_of(name) {
            return self.letter(letter);
        }
        match name {
            "par" => self.paragraph(None, false),
            "tab" => self.push(Content::Tab),
            "line" => self.push(Content::Break(Break::Line)),
            "lbr" => self.push(Content::Break(if number == Some(0) { Break::Line } else { Break::LineClear })),
            "page" => self.push(Content::Break(Break::Page)),
            "column" => self.push(Content::Break(Break::Column)),
            "chpgn" => self.push(Content::Field(Field::Page(None))),
            "chftn" if self.flow().is_note => self.push(Content::NoteNumber),
            "chftn" => self.flow().note_mark = Some(self.props()),
            "ftnalt" => self.flow().is_endnote = true,
            "cell" => {
                self.paragraph(Some(1), false);
                self.flow().tables.end_cell();
            }
            "nestcell" => {
                let depth = self.group().para.table_depth().max(2);
                self.paragraph(Some(depth), false);
                self.flow().tables.end_cell();
            }
            "row" => {
                let flow = self.flow();
                flow.tables.set_depth(1);
                let row = flow.row.finished();
                flow.tables.end_row(row);
            }
            "sect" => self.end_section(),
            "sectd" => {
                let before = std::mem::replace(&mut self.section, SectionLook::new(&self.page)).section;
                let section = &mut self.section.section;
                (section.headers, section.footers) = (before.headers, before.footers);
            }
            _ => {
                if !self.look_word(name, number)
                    && !self.line_word(name, number)
                    && !self.row_word(name, number)
                    && !self.section.word(name, number)
                {
                    self.document_word(name, number);
                }
            }
        }
    }

    /// Words for the look of letters and paragraphs.
    fn look_word(&mut self, name: &str, number: Option<i32>) -> bool {
        let Self { groups, tables, default_font, .. } = self;
        let Some(group) = groups.last_mut() else { return false };
        match name {
            "plain" => (group.look, group.props) = (Rc::new(TextLook::plain(*default_font, tables)), None),
            "pard" => group.para = Rc::default(),
            _ if Rc::make_mut(&mut group.look).word(name, number, tables) => group.props = None,
            _ => return Rc::make_mut(&mut group.para).word(name, number, tables),
        }
        true
    }

    /// Words for lines around something.
    fn line_word(&mut self, name: &str, number: Option<i32>) -> bool {
        let is_inner = self.goal() == Goal::InnerRow;
        let Self { groups, flows, tables, section, .. } = self;
        let (Some(group), Some(flow)) = (groups.last_mut(), flows.last_mut()) else { return false };
        if let Some(place) = border::place(name) {
            (flow.place, flow.line) = (place, Line::default());
            return true;
        }
        if !flow.line.word(name, number, tables) {
            return false;
        }
        let border = flow.line.border();
        let row = if is_inner { &mut flow.inner_row } else { &mut flow.row };
        match flow.place {
            Place::Nowhere => {}
            Place::Text => {
                Rc::make_mut(&mut group.look).props.border = Some(border);
                group.props = None;
            }
            Place::Box => {
                let para = Rc::make_mut(&mut group.para);
                [Side::Top, Side::Left, Side::Bottom, Side::Right].into_iter().for_each(|side| para.border(side, border));
            }
            Place::Paragraph(side) => Rc::make_mut(&mut group.para).border(side, border),
            Place::Row(side) => row.border(side, border),
            Place::Cell(side) => row.cell_border(side, border),
            Place::Page(side) => section.border(side, border),
        }
        true
    }

    fn row_word(&mut self, name: &str, number: Option<i32>) -> bool {
        let is_inner = self.goal() == Goal::InnerRow;
        let Self { flows, tables, .. } = self;
        let Some(flow) = flows.last_mut() else { return false };
        let row = if is_inner { &mut flow.inner_row } else { &mut flow.row };
        match name {
            "trowd" => *row = RowDraft::default(),
            "nestrow" => {
                let row = flow.inner_row.finished();
                flow.tables.set_depth(flow.tables.depth().max(2));
                flow.tables.end_row(row);
            }
            _ => return row.word(name, number, tables),
        }
        true
    }

    /// The paragraph ends here. `depth`: how many tables it is in, if its end
    /// says more about that than its properties.
    fn paragraph(&mut self, depth: Option<usize>, ends_section: bool) {
        let mark = self.props();
        let group = self.group();
        let (para, is_deleted) = (group.para.clone(), group.look.is_deleted);
        let flow = self.flow();
        flow.tables.set_depth(depth.unwrap_or_else(|| para.table_depth()));
        let paragraph = Paragraph {
            style: para.style.map(|style| format!("s{style}").into()),
            props: para.finished(),
            tabs: para.tabs.clone(),
            content: flow.inlines.take(),
            mark: (*mark).clone(),
            ends_section,
            joins_next: is_deleted && !ends_section && depth.is_none(),
            label: None,
        };
        flow.tables.push(Block::Paragraph(Rc::new(paragraph)));
    }

    fn end_section(&mut self) {
        if self.flows.len() > 1 {
            return self.paragraph(None, false);
        }
        self.paragraph(Some(0), true);
        self.keep_section();
        let section = &mut self.section.section;
        (section.headers, section.footers) = Default::default();
    }

    fn keep_section(&mut self) {
        let mut section = self.section.finished();
        if let Some(before) = self.sections.last() {
            section.headers.inherit(&before.headers);
            section.footers.inherit(&before.footers);
        }
        self.sections.push(section);
    }

    /// Words about the whole document.
    fn document_word(&mut self, name: &str, number: Option<i32>) {
        let value = number.unwrap_or(0);
        let is_on = number != Some(0);
        let settings = &mut self.settings;
        match name {
            "ansicpg" if value > 0 => self.code_page = u16::try_from(value).unwrap_or(1252),
            "mac" => self.code_page = 10_000,
            "pc" => self.code_page = 437,
            "pca" => self.code_page = 850,
            "deff" => self.default_font = value,
            "facingp" => settings.even_and_odd = is_on,
            "margmirror" => settings.mirror_margins = is_on,
            "gutterprl" => settings.gutter_at_top = is_on,
            "deftab" if value > 0 => settings.default_tab = super::look::twips(number),
            "htmautsp" => settings.no_html_spacing = !is_on,
            "viewbksp" => settings.shows_background = value == 1,
            "widowctrl" => self.widow_control = is_on,
            _ => {
                let notes = match name.strip_prefix("aftn") {
                    Some(rest) => Some((&mut settings.endnote_format, rest)),
                    None => name.strip_prefix("ftn").map(|rest| (&mut settings.footnote_format, rest)),
                };
                if let Some((format, word)) = notes {
                    return note_word(format, word, value);
                }
                if name == "aendnotes" {
                    settings.endnote_format.near = true;
                    return;
                }
                // Sections that were begun already follow the document.
                super::look::page_word(&mut self.page, name, number);
                super::look::page_word(&mut self.section.section, name, number);
            }
        }
    }

    fn finish(mut self) -> Rtf {
        let has_rest = !self.flow().inlines.is_empty();
        if has_rest || self.flow().tables.is_empty() {
            self.paragraph(None, false);
        }
        let mut body = self.flow().tables.finish();
        join_deleted(&mut body);
        let last = match body.last_mut() {
            Some(Block::Paragraph(last)) => Rc::get_mut(last).filter(|last| last.ends_section),
            _ => None,
        };
        match last {
            // Nothing comes after this section.
            Some(last) => last.ends_section = false,
            None => self.keep_section(),
        }
        let pictures = OldPictures::new(Data(&[]), Rc::default(), self.data.into());
        let mut document = Document::new(Box::new(Parts { body, stories: self.stories, notes: self.notes, pictures }));
        document.lists = self.lists.lists;
        document.settings = self.settings;
        document.sections = self.sections;
        document.links = self.links;
        document.saved_pages = self.saved_pages;
        document.styles.default_para.widow_control = Some(self.widow_control);
        Rtf { document, title: self.title, author: self.author }
    }
}

fn story_place(name: &str) -> Option<StoryPlace> {
    let (is_footer, rest) = match name.strip_prefix("footer") {
        Some(rest) => (true, rest),
        None => (false, name.strip_prefix("header")?),
    };
    let pages = match rest {
        "" => Pages::All,
        "r" => Pages::Odd,
        "f" => Pages::First,
        "l" => Pages::Even,
        _ => return None,
    };
    Some(StoryPlace { is_footer, pages })
}

fn note_word(format: &mut NoteFormat, word: &str, value: i32) {
    match word {
        "start" => format.start = Some(i64::from(value)),
        "restart" => format.restart = NoteRestart::Section,
        "rstpg" => format.restart = NoteRestart::Page,
        "rstcont" => format.restart = NoteRestart::Never,
        "tj" => format.near = true,
        "nar" => format.format = Some(format_of_code(0)),
        "nruc" => format.format = Some(format_of_code(1)),
        "nrlc" => format.format = Some(format_of_code(2)),
        "nauc" => format.format = Some(format_of_code(3)),
        "nalc" => format.format = Some(format_of_code(4)),
        "nchi" => format.format = Some(format_of_code(9)),
        _ => {}
    }
}

/// Words that stand for a letter.
fn letter_of(name: &str) -> Option<char> {
    Some(match name {
        "emdash" => '—',
        "endash" => '–',
        "lquote" => '‘',
        "rquote" => '’',
        "ldblquote" => '“',
        "rdblquote" => '”',
        "bullet" => '•',
        "emspace" => '\u{2003}',
        "enspace" => '\u{2002}',
        "qmspace" => '\u{2005}',
        "zwj" => '\u{200D}',
        "zwnj" => '\u{200C}',
        "zwbo" => '\u{200B}',
        "zwnbo" => '\u{2060}',
        "ltrmark" => '\u{200E}',
        "rtlmark" => '\u{200F}',
        _ => return None,
    })
}

// Borders of paragraphs and pages.

impl ParaLook {
    fn border(&mut self, side: Side, border: Option<Border>) {
        let p = &mut self.props;
        *match side {
            Side::Top => &mut p.border_top,
            Side::Left => &mut p.border_left,
            Side::Bottom => &mut p.border_bottom,
            Side::Right => &mut p.border_right,
            _ => &mut p.border_between,
        } = Some(border);
    }
}

impl SectionLook {
    fn border(&mut self, side: Side, border: Option<Border>) {
        let edges = &mut self.section.borders.edges;
        *match side {
            Side::Top => &mut edges.top,
            Side::Left => &mut edges.left,
            Side::Bottom => &mut edges.bottom,
            Side::Right => &mut edges.right,
            _ => return,
        } = border;
    }
}
