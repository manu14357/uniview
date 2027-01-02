//! What a place has to be able to do so that files can be listed, copied and deleted there.

use std::io::Read;

use crate::item::Item;

/// Why something did not work, as far as it matters for what comes next.
#[derive(Debug, Clone, PartialEq)]
pub enum Trouble {
    /// To be told as it is.
    Words(String),
    /// The connection is gone. It can be worth trying again.
    Broken(String),
    /// A file cannot be read or written from its middle on.
    CannotGoOn,
    /// The name or the password is missing, or is not the right one.
    Password(String),
    /// Nobody vouches for the certificate of the server.
    Certificate { fingerprint: String, reason: String },
    /// The server does not know how to encrypt.
    NoEncryption,
}

pub type Answer<T> = Result<T, Trouble>;

impl Trouble {
    pub fn words(text: impl Into<String>) -> Trouble {
        Trouble::Words(text.into())
    }
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Trouble::Words(text) | Trouble::Broken(text) | Trouble::Password(text) => out.write_str(text),
            Trouble::CannotGoOn => out.write_str("The copy broke off, and this server cannot go on in the middle of a file. Try again."),
            Trouble::Certificate { .. } => out.write_str("It is not sure that this is the right server. Look at its certificate before you go on."),
            Trouble::NoEncryption => out.write_str("This server does not offer encryption."),
        }
    }
}

/// The folders to something, and its name at last.
pub type Pieces<'a> = &'a [String];

pub trait Place: Send + Sync {
    /// What is in a folder, in no order.
    fn list(&self, folder: Pieces) -> Answer<Vec<Item>>;

    /// What is known of one file or folder. `None` if it is not there.
    fn about(&self, path: Pieces) -> Answer<Option<Item>> {
        let Some((name, folder)) = path.split_last() else { return Ok(None) };
        Ok(self.list(folder)?.into_iter().find(|item| item.name == *name))
    }

    /// `None` if it is not there.
    fn size_of(&self, file: Pieces) -> Answer<Option<u64>> {
        Ok(self.about(file)?.map(|item| item.size))
    }

    /// Whether something has this path, as far as that can be told quickly.
    fn seems_taken(&self, _path: Pieces) -> bool {
        false
    }

    /// The bytes of a file, without the first `from`.
    fn read(&self, file: Pieces, from: u64) -> Answer<Box<dyn Read + Send>>;

    /// Writes a file to its end. `from`: so many bytes are there already, and `content` begins after them.
    /// `size` is that of `content`.
    fn write(&self, file: Pieces, content: &mut dyn Read, size: u64, from: u64) -> Answer<()>;

    fn make_folder(&self, path: Pieces) -> Answer<()>;
    fn rename(&self, from: Pieces, to: Pieces) -> Answer<()>;
    fn remove_file(&self, path: Pieces) -> Answer<()>;
    /// An empty one.
    fn remove_folder(&self, path: Pieces) -> Answer<()>;

    /// The free bytes, and all of them.
    fn free(&self) -> Option<(u64, u64)> {
        None
    }

    /// Whether a file can be read and written from its middle on.
    fn goes_on(&self) -> bool {
        false
    }

    /// Whether something can quickly get another name and another folder. Else files are written under their own name at once.
    fn can_move(&self) -> bool {
        false
    }

    /// Gives a file the time it was changed, if the place can do that.
    fn set_modified(&self, _file: Pieces, _modified: u64) {}
}
