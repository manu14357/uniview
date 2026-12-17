/// Why a file cannot be shown, as a sentence for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError(pub(crate) String);

impl ReadError {
    /// The file breaks the rules of the format; `what` ends the sentence.
    pub(crate) fn damaged(what: impl std::fmt::Display) -> Self {
        Self(format!("This glTF file is damaged: {what}."))
    }
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ReadError {}
