//! What every 3D format reader of UniView shares.
//!
//! A reader turns a file into a [`Scene`]: meshes, each stored once, and a
//! tree of parts that place them. [`Scene::pack`] lays the scene out in the
//! buffers the WebGL viewer uploads as they are.

mod edges;
mod json;
mod pack;
#[cfg(target_arch = "wasm32")]
mod panic;
mod scene;

#[cfg(feature = "cadmpeg")]
mod document;
#[cfg(feature = "cadmpeg")]
mod size;
#[cfg(feature = "cadmpeg")]
mod smooth;

#[cfg(feature = "cadmpeg")]
pub use document::{read, read_with, ReadError};
pub use pack::PackedModel;
pub use scene::{Mesh, Node, Placement, Scene, DEFAULT_COLOR, IDENTITY};
