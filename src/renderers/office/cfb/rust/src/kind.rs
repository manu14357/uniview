use crate::{CompoundFile, ROOT};

/// What a compound file holds, by its streams.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `.xls` of Excel 97 and later (BIFF8, stream `Workbook`).
    Excel,
    /// `.xls` of Excel 5 and 95 (stream `Book`).
    ExcelOld,
    /// `.doc`
    Word,
    /// `.ppt`
    PowerPoint,
    /// `.msg`
    Outlook,
    /// A `.docx`, `.xlsx` or `.pptx` protected with a password; see
    /// [`crate::decrypt_office`].
    Protected,
    /// An Office file whose rights are managed by a server; nobody else can open it.
    RightsManaged,
    Unknown,
}

impl Kind {
    /// Look at the streams on top of the tree. Some files hold two documents,
    /// such as a Word file with an Excel stream in it; the order here is the
    /// one the programs use.
    pub fn of<D: AsRef<[u8]>>(file: &CompoundFile<D>) -> Kind {
        let has = |name: &str| file.child(ROOT, name).is_some();
        if has("EncryptedPackage") {
            return if has("EncryptionInfo") { Kind::Protected } else { Kind::RightsManaged };
        }
        if has("\u{9}DRMContent") {
            return Kind::RightsManaged;
        }
        if has("__properties_version1.0") {
            return Kind::Outlook;
        }
        if has("WordDocument") {
            return Kind::Word;
        }
        if has("PowerPoint Document") || has("PP97_DUALSTORAGE") {
            return Kind::PowerPoint;
        }
        if has("Workbook") {
            return Kind::Excel;
        }
        if has("Book") {
            return Kind::ExcelOld;
        }
        Kind::Unknown
    }
}
