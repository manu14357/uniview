//! Office Open XML packages: a zip archive of parts, the relationships
//! between them, and the XML inside them.
//!
//! ```no_run
//! use uniview_opc::{xml::Ns, OpenError, Package};
//!
//! fn first_heading(file: Vec<u8>) -> Result<(), OpenError> {
//!     let package = Package::open(file)?; // reads the directory only
//!     let main = package.main_part().ok_or(OpenError::Damaged)?;
//!     let text = package.xml(&main).ok_or(OpenError::Damaged)?; // inflates this part
//!     let mut xml = uniview_opc::xml::Reader::new(&text);
//!     while let Some(event) = xml.next_event() {
//!         if let uniview_opc::xml::Event::Start(tag) = event {
//!             if tag.is(Ns::Word, "hyperlink") {
//!                 let _target = tag.rel("id").and_then(|id| package.rels(&main).get(&id).cloned());
//!             }
//!         }
//!     }
//!     Ok(())
//! }
//! ```
//!
//! Files come from strangers. Nothing here panics on a broken file, follows an
//! external link, or allocates what a file merely claims; what cannot be read
//! is missing, and the rest of the package still works.

#![forbid(unsafe_code)]

pub mod package;
pub mod properties;
pub mod relationships;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod tree;
pub mod unpack;
pub mod xml;
pub mod zip;

pub use package::{Kind, OpenError, Package};
pub use properties::Properties;
pub use relationships::{Relationship, Relationships, Target};
pub use tree::{Node, Tree};
