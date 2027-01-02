//! One USD file as a tree of prims, whichever of the two forms it is stored
//! in. Values stay packed until somebody asks for them.

use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::HashMap;
use std::ops::Range;

use crate::binary::Binary;
use crate::error::ReadError;
use crate::{binary, text};

/// A value as the layer stores it: a representation of the binary form, or
/// start and length of a piece of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Raw(pub u64);

impl Raw {
    pub fn span(start: usize, end: usize) -> Self {
        Self((start as u64) << 32 | (end - start) as u64)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub start: u32,
    pub length: u32,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        Self { start: start as u32, length: (end - start) as u32 }
    }
}

/// What a prim, a property or the layer states that is of use here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Specifier,
    TypeName,
    Active,
    Instanceable,
    DisplayName,
    References,
    Payload,
    Inherits,
    Specializes,
    VariantSelection,
    PrimChildren,
    Default,
    TimeSamples,
    Targets,
    Connections,
    Interpolation,
    BindingStrength,
    Weight,
    SubLayers,
    DefaultPrim,
    MetersPerUnit,
    UpAxis,
    StartTimeCode,
    InactiveIds,
}

impl Field {
    pub fn named(name: &[u8]) -> Option<Self> {
        Some(match name {
            b"specifier" => Self::Specifier,
            b"typeName" => Self::TypeName,
            b"active" => Self::Active,
            b"instanceable" => Self::Instanceable,
            b"displayName" => Self::DisplayName,
            b"references" => Self::References,
            b"payload" => Self::Payload,
            b"inheritPaths" | b"inherits" => Self::Inherits,
            b"specializes" => Self::Specializes,
            b"variantSelection" | b"variants" => Self::VariantSelection,
            b"primChildren" => Self::PrimChildren,
            b"default" => Self::Default,
            b"timeSamples" => Self::TimeSamples,
            b"targetPaths" => Self::Targets,
            b"connectionPaths" => Self::Connections,
            b"interpolation" => Self::Interpolation,
            b"bindMaterialAs" => Self::BindingStrength,
            b"weight" => Self::Weight,
            b"subLayers" => Self::SubLayers,
            b"defaultPrim" => Self::DefaultPrim,
            b"metersPerUnit" => Self::MetersPerUnit,
            b"upAxis" => Self::UpAxis,
            b"startTimeCode" => Self::StartTimeCode,
            b"inactiveIds" => Self::InactiveIds,
            _ => return None,
        })
    }
}

/// A prim, or a variant of one: a variant's children and properties stand for
/// those of the prim.
#[derive(Debug, Clone, Default)]
pub struct Prim {
    pub name: Span,
    /// The variant set, for a variant.
    pub set: Option<Span>,
    pub parent: u32,
    /// In [`Layer::children`].
    pub children: Range<u32>,
    /// In [`Layer::properties`].
    pub properties: Range<u32>,
    /// In [`Layer::fields`].
    pub fields: Range<u32>,
}

#[derive(Debug, Clone)]
pub struct Property {
    pub name: Span,
    pub fields: Range<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Specifier {
    Def,
    Over,
    Class,
}

/// The prims and everything they hold, in flat lists. Prim 0 is the layer.
#[derive(Debug, Default)]
pub struct Tree {
    pub prims: Vec<Prim>,
    pub children: Vec<u32>,
    pub properties: Vec<Property>,
    pub fields: Vec<(Field, Raw)>,
}

pub struct Layer<'a> {
    /// What names are cut from.
    pub names: Cow<'a, [u8]>,
    pub tree: Tree,
    /// `None` for the text form, whose values are cut from `names`.
    pub binary: Option<Binary<'a>>,
    /// Children by parent and the hash of their name, for parents with many.
    many: OnceCell<HashMap<(u32, u64), Vec<u32>>>,
}

/// A change to a list, or the whole list.
#[derive(Debug, Clone, PartialEq)]
pub struct ListOp<T> {
    pub explicit: bool,
    /// The whole list, or what comes first.
    pub first: Vec<T>,
    pub last: Vec<T>,
    pub deleted: Vec<T>,
}

impl<T> Default for ListOp<T> {
    fn default() -> Self {
        Self { explicit: false, first: Vec::new(), last: Vec::new(), deleted: Vec::new() }
    }
}

impl<T: PartialEq> ListOp<T> {
    /// Applies the change to what weaker layers say.
    pub fn apply(self, list: &mut Vec<T>) {
        if self.explicit {
            *list = self.first;
            return;
        }
        let changes = |item: &T| [&self.first, &self.last, &self.deleted].iter().any(|l| l.contains(item));
        list.retain(|item| !changes(item));
        list.splice(0..0, self.first);
        list.extend(self.last);
    }

    pub fn map<U>(self, change: impl FnMut(T) -> Option<U>) -> ListOp<U> {
        let mut change = change;
        let mut all = |list: Vec<T>| list.into_iter().filter_map(&mut change).collect();
        ListOp { explicit: self.explicit, first: all(self.first), last: all(self.last), deleted: all(self.deleted) }
    }
}

/// Where a reference or payload leads: a file, or this one if empty, and a
/// prim in it, or its default prim if empty.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Reference {
    pub file: String,
    pub prim: String,
}

/// Up to 16 numbers of one value: a number, vector, quaternion or matrix.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Numbers {
    pub values: [f64; 16],
    pub count: usize,
}

/// A number type arrays are read into.
pub trait Real: Copy + Default {
    fn from_f32(value: f32) -> Self;
    fn from_f64(value: f64) -> Self;
    fn to_f64(self) -> f64;
}

impl Real for f32 {
    fn from_f32(value: f32) -> Self {
        value
    }
    fn from_f64(value: f64) -> Self {
        value as Self
    }
    fn to_f64(self) -> f64 {
        Self::into(self)
    }
}

impl Real for f64 {
    fn from_f32(value: f32) -> Self {
        Self::from(value)
    }
    fn from_f64(value: f64) -> Self {
        value
    }
    fn to_f64(self) -> f64 {
        self
    }
}

/// With more children than this they are found through an index.
const FEW: usize = 24;

fn hash(name: &[u8]) -> u64 {
    name.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3))
}

impl<'a> Layer<'a> {
    pub fn read(data: &'a [u8]) -> Result<Self, ReadError> {
        let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
        if data.starts_with(binary::MAGIC) {
            binary::read(data)
        } else if data.starts_with(b"#usda") {
            text::read(data)
        } else {
            Err(ReadError("This is not a USD file: it starts neither as the binary nor as the text form.".into()))
        }
    }

    pub fn new(names: Cow<'a, [u8]>, tree: Tree, binary: Option<Binary<'a>>) -> Self {
        Self { names, tree, binary, many: OnceCell::new() }
    }

    pub fn name(&self, span: Span) -> &[u8] {
        self.names.get(span.start as usize..span.start as usize + span.length as usize).unwrap_or_default()
    }

    pub fn prim(&self, index: u32) -> &Prim {
        &self.tree.prims[index as usize]
    }

    pub fn children(&self, prim: u32) -> &[u32] {
        let range = &self.prim(prim).children;
        &self.tree.children[range.start as usize..range.end as usize]
    }

    pub fn properties(&self, prim: u32) -> &[Property] {
        let range = &self.prim(prim).properties;
        &self.tree.properties[range.start as usize..range.end as usize]
    }

    fn fields(&self, range: &Range<u32>) -> &[(Field, Raw)] {
        &self.tree.fields[range.start as usize..range.end as usize]
    }

    /// What a prim states about itself.
    pub fn field(&self, prim: u32, field: Field) -> Option<Raw> {
        find(self.fields(&self.prim(prim).fields), field)
    }

    /// Whether a prim brings in others.
    pub fn has_arcs(&self, prim: u32) -> bool {
        let fields = self.fields(&self.prim(prim).fields);
        fields.iter().any(|(f, _)| matches!(f, Field::References | Field::Payload | Field::Inherits | Field::Specializes))
    }

    /// What a prim states about one of its properties. The text form may name
    /// a property several times, once for each thing it states.
    pub fn property(&self, prim: u32, name: &[u8], field: Field) -> Option<Raw> {
        let same = self.properties(prim).iter().filter(|p| self.name(p.name) == name);
        same.filter_map(|p| find(self.fields(&p.fields), field)).next()
    }

    pub fn has_property(&self, prim: u32, name: &[u8]) -> bool {
        self.properties(prim).iter().any(|p| self.name(p.name) == name)
    }

    /// The child prim of this name.
    pub fn child(&self, prim: u32, name: &[u8]) -> Option<u32> {
        let children = self.children(prim);
        let is = |child: &u32| self.prim(*child).set.is_none() && self.name(self.prim(*child).name) == name;
        if children.len() <= FEW {
            return children.iter().copied().find(is);
        }
        let many = self.many.get_or_init(|| {
            let mut many: HashMap<_, Vec<u32>> = HashMap::new();
            for parent in (0..self.tree.prims.len() as u32).filter(|p| self.children(*p).len() > FEW) {
                for child in self.children(parent) {
                    many.entry((parent, hash(self.name(self.prim(*child).name)))).or_default().push(*child);
                }
            }
            many
        });
        many.get(&(prim, hash(name)))?.iter().copied().find(is)
    }

    /// The path of a prim; the variants it is in are left out.
    pub fn path(&self, prim: u32) -> String {
        let mut names = Vec::new();
        let mut at = prim;
        while at != 0 {
            if self.prim(at).set.is_none() {
                names.push(self.name(self.prim(at).name));
            }
            at = self.prim(at).parent;
        }
        if names.is_empty() {
            return "/".into();
        }
        names.iter().rev().fold(String::new(), |path, name| path + "/" + &String::from_utf8_lossy(name))
    }

    /// A token, string or file name.
    pub fn word(&self, raw: Raw) -> Option<Cow<'_, str>> {
        match &self.binary {
            Some(binary) => Some(String::from_utf8_lossy(self.name(binary.word(raw)?))),
            None => text::word(&self.names, raw),
        }
    }

    pub fn words(&self, raw: Raw) -> Option<Vec<Cow<'_, str>>> {
        match &self.binary {
            Some(binary) => Some(binary.words(raw)?.into_iter().map(|w| String::from_utf8_lossy(self.name(w))).collect()),
            None => text::words(&self.names, raw),
        }
    }

    /// How a prim is stated: to add to one that exists, as a model for others,
    /// or as itself.
    pub fn specifier(&self, prim: u32) -> Specifier {
        let Some(raw) = self.field(prim, Field::Specifier) else {
            return Specifier::Over;
        };
        let word = if self.binary.is_some() { None } else { self.word(raw) };
        match (word.as_deref(), self.number(raw)) {
            (Some("def"), _) | (None, Some(0.0)) => Specifier::Def,
            (Some("class"), _) | (None, Some(2.0)) => Specifier::Class,
            _ => Specifier::Over,
        }
    }

    pub fn truth(&self, raw: Raw) -> Option<bool> {
        match &self.binary {
            Some(_) => Some(self.number(raw)? != 0.0),
            None => text::truth(&self.names, raw),
        }
    }

    pub fn numbers(&self, raw: Raw) -> Option<Numbers> {
        match &self.binary {
            Some(binary) => binary.numbers(raw),
            None => text::numbers(&self.names, raw),
        }
    }

    pub fn number(&self, raw: Raw) -> Option<f64> {
        self.numbers(raw).map(|n| n.values[0])
    }

    /// An array of vectors of `N` numbers.
    pub fn reals<T: Real, const N: usize>(&self, raw: Raw) -> Option<Vec<[T; N]>> {
        match &self.binary {
            Some(binary) => binary.reals(raw),
            None => text::reals(&self.names, raw),
        }
    }

    pub fn integers(&self, raw: Raw) -> Option<Vec<i32>> {
        match &self.binary {
            Some(binary) => binary.integers(raw),
            None => text::integers(&self.names, raw),
        }
    }

    /// Whether the value says that there is none.
    pub fn is_blocked(&self, raw: Raw) -> bool {
        match &self.binary {
            Some(_) => binary::is_blocked(raw),
            None => text::is_blocked(&self.names, raw),
        }
    }

    /// Whether the value only changes that of weaker layers.
    pub fn is_edit(&self, raw: Raw) -> bool {
        match &self.binary {
            Some(_) => binary::is_edit(raw),
            None => text::is_edit(&self.names, raw),
        }
    }

    /// The value at a time: that of the last sample before it, or the first.
    /// Behind it, for a time between two, the next one and its share.
    pub fn sample(&self, samples: Raw, time: f64) -> Option<(Raw, Option<(Raw, f64)>)> {
        match &self.binary {
            Some(binary) => binary.sample(samples, time),
            None => text::sample(&self.names, samples, time),
        }
    }

    /// Paths a relationship, connection or prim lists, in absolute form.
    pub fn paths(&self, prim: u32, raw: Raw) -> ListOp<String> {
        match &self.binary {
            Some(binary) => binary.paths(&self.names, raw),
            None => {
                let base = self.path(prim);
                text::references(&self.names, raw).map(|r| Some(absolute(&base, &r.prim)))
            }
        }
    }

    pub fn references(&self, raw: Raw) -> ListOp<Reference> {
        match &self.binary {
            Some(binary) => binary.references(&self.names, raw),
            None => text::references(&self.names, raw),
        }
    }

    /// A list of numbers that layers change together.
    pub fn numbered(&self, raw: Raw) -> ListOp<i32> {
        match &self.binary {
            Some(binary) => binary.numbered(raw),
            None => text::numbered(&self.names, raw),
        }
    }

    /// Paths of a property by its name, all statements of the layer together.
    pub fn property_paths(&self, prim: u32, name: &[u8], field: Field) -> Vec<ListOp<String>> {
        let same = self.properties(prim).iter().filter(|p| self.name(p.name) == name);
        let raws = same.flat_map(|p| self.fields(&p.fields)).filter(|(f, _)| *f == field);
        raws.map(|(_, raw)| self.paths(prim, *raw)).collect()
    }

    /// Every statement of a list: the text form has one for each change.
    pub fn statements(&self, prim: u32, field: Field) -> impl Iterator<Item = Raw> + '_ {
        self.fields(&self.prim(prim).fields).iter().filter(move |(f, _)| *f == field).map(|(_, raw)| *raw)
    }

    /// The variant chosen for each variant set.
    pub fn selections(&self, raw: Raw) -> Vec<(String, String)> {
        match &self.binary {
            Some(binary) => binary.selections(&self.names, raw),
            None => text::selections(&self.names, raw),
        }
    }
}

fn find(fields: &[(Field, Raw)], field: Field) -> Option<Raw> {
    fields.iter().find(|(f, _)| *f == field).map(|(_, raw)| *raw)
}

/// The names in a path.
pub fn steps(path: &str) -> impl Iterator<Item = &str> {
    path.split('/').filter(|step| !step.is_empty())
}

/// A path as seen from the prim at `base`.
fn absolute(base: &str, path: &str) -> String {
    if path.starts_with('/') || path.is_empty() {
        return path.to_owned();
    }
    if path.starts_with('.') && !path.starts_with("..") {
        return format!("{base}{path}"); // a property of the prim itself
    }
    let mut names: Vec<&str> = steps(base).collect();
    for step in steps(path) {
        match step {
            ".." => drop(names.pop()),
            _ => names.push(step),
        }
    }
    names.iter().fold(String::new(), |path, name| path + "/" + name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_relative_paths() {
        assert_eq!(absolute("/A/B", "../C"), "/A/C");
        assert_eq!(absolute("/A/B", ".size"), "/A/B.size");
        assert_eq!(absolute("/A/B", "C/D.x"), "/A/B/C/D.x");
        assert_eq!(absolute("/A", "/X"), "/X");
    }

    #[test]
    fn changes_lists() {
        let mut list = vec![1, 2, 3];
        ListOp { first: vec![3, 4], last: vec![1], deleted: vec![2], explicit: false }.apply(&mut list);
        assert_eq!(list, [3, 4, 1]);
        ListOp { explicit: true, first: vec![7], ..ListOp::default() }.apply(&mut list);
        assert_eq!(list, [7]);
    }
}
