//! Compound files (OLE2, "CFB"): the container of `.xls`, `.doc`, `.ppt`,
//! `.msg` and protected Office files.
//!
//! ```
//! use uniview_cfb::{CompoundFile, Writer};
//!
//! let file = Writer::new().stream("Storage/Contents", b"hello").finish();
//! let cfb = CompoundFile::open(file)?; // any AsRef<[u8]>: Vec<u8>, &[u8], Rc<[u8]>
//! assert_eq!(&*cfb.read("storage/contents")?, b"hello"); // names ignore case
//! # Ok::<(), uniview_cfb::Error>(())
//! ```
//!
//! - [`CompoundFile`]: the directory tree, and streams read when asked for, as
//!   a whole or in part. Damaged files give what is left of them.
//! - [`Kind`]: which program wrote the file, and whether it is protected.
//! - [`Properties`]: title, author and the like.
//! - [`decrypt_office`]: the `.docx`, `.xlsx` or `.pptx` inside a protected
//!   file; [`BinaryKey`] and [`XorKey`] for protected `.doc`, `.xls` and `.ppt`.
//! - [`text`]: text in code pages and named character sets, without tables in
//!   the engine: in the browser its `TextDecoder` does the work.
//! - [`Writer`]: builds compound files, for tests and for embedded documents.
//!
//! Errors display as `[code] Message.`, ready to be returned to the page.

mod container;
mod crypt;
mod error;
mod kind;
mod properties;
pub mod text;
mod writer;

pub use container::{is_compound_file, CompoundFile, Entry, EntryKind, ROOT};
pub use crypt::{decrypt_office, BinaryKey, XorKey, DEFAULT_PASSWORD};
pub use error::Error;
pub use kind::Kind;
pub use properties::{Properties, PropertySet, Value};
pub use writer::Writer;
