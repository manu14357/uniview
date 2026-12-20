//! The namespaces of Office files.

/// A namespace, whichever address (transitional or strict) the file uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ns {
    /// No namespace at all.
    None,
    /// One that nothing here needs.
    Other,

    /// `r:`, the attributes that name a relationship.
    Relationships,
    /// The elements of a `.rels` part.
    PackageRelationships,
    ContentTypes,
    /// `mc:`; the reader deals with it.
    Compatibility,
    CoreProperties,
    ExtendedProperties,
    VariantTypes,
    /// `dc:`
    DublinCore,
    /// `dcterms:`
    DublinCoreTerms,

    /// `a:`
    Drawing,
    /// `pic:`
    Picture,
    /// `c:`
    Chart,
    /// `cdr:`, shapes drawn over a chart.
    ChartDrawing,
    /// `cx:`, the chart kinds of 2016.
    ChartExtended,
    /// `dgm:`
    Diagram,
    /// `dsp:`, the drawing that SmartArt was last shown as.
    DiagramDrawing,
    /// `a14:`
    Drawing2010,
    /// `asvg:`
    Svg,
    /// `c14:`
    Chart2007,
    /// `c15:` and `c16:`
    Chart2012,

    /// `p:`
    Presentation,
    /// `p14:`
    Presentation2010,
    /// `p15:`
    Presentation2012,

    /// `w:`
    Word,
    /// `w14:`
    Word2010,
    /// `w15:`
    Word2012,
    /// `wp:`
    WordDrawing,
    /// `wp14:`
    WordDrawing2010,
    /// `wps:`
    WordShape,
    /// `wpg:`
    WordGroup,
    /// `wpc:`
    WordCanvas,
    /// `m:`
    Math,

    /// The worksheet namespace, usually without a prefix.
    Sheet,
    /// `x14:`
    Sheet2009,
    /// `xdr:`
    SheetDrawing,

    /// `v:`
    Vml,
    /// `o:`, additions to VML.
    VmlOffice,
    /// `w10:`
    VmlWord,
    /// `x:` inside VML.
    VmlExcel,

    /// `office:` of an OpenDocument file.
    OdfOffice,
    OdfTable,
    OdfText,
    OdfStyle,
    /// `fo:`
    OdfFormat,
    /// `number:`
    OdfNumber,
    OdfDraw,
    OdfManifest,
}

impl Ns {
    /// The namespace with this address.
    pub fn of(address: &str) -> Self {
        if address.is_empty() {
            return Self::None;
        }
        let office = address
            .strip_prefix("http://schemas.openxmlformats.org/")
            .or_else(|| address.strip_prefix("http://purl.oclc.org/ooxml/"));
        if let Some(path) = office {
            // Transitional addresses differ by a year: drawingml/2006/main.
            let (first, rest) = path.split_once('/').unwrap_or((path, ""));
            return Self::office(first, rest.strip_prefix("2006/").unwrap_or(rest));
        }
        if let Some(path) = address.strip_prefix("http://schemas.microsoft.com/office/") {
            return Self::microsoft(path);
        }
        if let Some(path) = address.strip_prefix("urn:oasis:names:tc:opendocument:xmlns:") {
            return Self::open_document(path.split_once(':').map_or(path, |(name, _)| name));
        }
        match address {
            "urn:schemas-microsoft-com:vml" => Self::Vml,
            "urn:schemas-microsoft-com:office:office" => Self::VmlOffice,
            "urn:schemas-microsoft-com:office:word" => Self::VmlWord,
            "urn:schemas-microsoft-com:office:excel" => Self::VmlExcel,
            "http://purl.org/dc/elements/1.1/" => Self::DublinCore,
            "http://purl.org/dc/terms/" => Self::DublinCoreTerms,
            _ => Self::Other,
        }
    }

    fn office(first: &str, rest: &str) -> Self {
        match (first, rest) {
            ("drawingml", "main") => Self::Drawing,
            ("drawingml", "picture") => Self::Picture,
            ("drawingml", "chart") => Self::Chart,
            ("drawingml", "chartDrawing") => Self::ChartDrawing,
            ("drawingml", "diagram") => Self::Diagram,
            ("drawingml", "wordprocessingDrawing") => Self::WordDrawing,
            ("drawingml", "spreadsheetDrawing") => Self::SheetDrawing,
            ("presentationml", "main") => Self::Presentation,
            ("wordprocessingml", "main") => Self::Word,
            ("spreadsheetml", "main") => Self::Sheet,
            ("officeDocument", "relationships") => Self::Relationships,
            ("officeDocument", "extended-properties" | "extendedProperties") => Self::ExtendedProperties,
            ("officeDocument", "docPropsVTypes") => Self::VariantTypes,
            ("officeDocument", "math") => Self::Math,
            ("package", "relationships") => Self::PackageRelationships,
            ("package", "content-types") => Self::ContentTypes,
            ("package", "metadata/core-properties") => Self::CoreProperties,
            ("markup-compatibility", _) => Self::Compatibility,
            _ => Self::Other,
        }
    }

    fn microsoft(path: &str) -> Self {
        match path {
            "drawing/2008/diagram" => Self::DiagramDrawing,
            "drawing/2010/main" => Self::Drawing2010,
            "drawing/2016/SVG/main" => Self::Svg,
            "drawing/2007/8/2/chart" => Self::Chart2007,
            "drawing/2012/chart" | "drawing/2014/chart" => Self::Chart2012,
            "powerpoint/2010/main" => Self::Presentation2010,
            "powerpoint/2012/main" => Self::Presentation2012,
            "word/2010/wordml" => Self::Word2010,
            "word/2012/wordml" => Self::Word2012,
            "word/2010/wordprocessingDrawing" => Self::WordDrawing2010,
            "word/2010/wordprocessingShape" => Self::WordShape,
            "word/2010/wordprocessingGroup" => Self::WordGroup,
            "word/2010/wordprocessingCanvas" => Self::WordCanvas,
            "spreadsheetml/2009/9/main" => Self::Sheet2009,
            // Every month of Office 2016 had an address of its own.
            _ if path.starts_with("drawing/") && path.ends_with("/chartex") => Self::ChartExtended,
            _ => Self::Other,
        }
    }

    fn open_document(name: &str) -> Self {
        match name {
            "office" => Self::OdfOffice,
            "table" => Self::OdfTable,
            "text" => Self::OdfText,
            "style" => Self::OdfStyle,
            "xsl-fo-compatible" => Self::OdfFormat,
            "datastyle" => Self::OdfNumber,
            "drawing" => Self::OdfDraw,
            "manifest" => Self::OdfManifest,
            _ => Self::Other,
        }
    }

    /// What an undeclared prefix stands for in the files Office writes.
    pub(super) fn usual(prefix: &str) -> Self {
        match prefix {
            "" => Self::None,
            "a" => Self::Drawing,
            "c" => Self::Chart,
            "p" => Self::Presentation,
            "pic" => Self::Picture,
            "r" => Self::Relationships,
            "w" => Self::Word,
            "wp" => Self::WordDrawing,
            "wps" => Self::WordShape,
            "wpg" => Self::WordGroup,
            "w14" => Self::Word2010,
            "xdr" => Self::SheetDrawing,
            "mc" => Self::Compatibility,
            "v" => Self::Vml,
            "o" => Self::VmlOffice,
            "m" => Self::Math,
            "a14" => Self::Drawing2010,
            "p14" => Self::Presentation2010,
            _ => Self::Other,
        }
    }
}
