//! What every 3D format reader of UniView shares.
//!
//! A reader turns a file into a [`Scene`]: meshes, each stored once, and a
//! tree of parts that place them. [`Scene::pack`] lays the scene out in the
//! blocks of buffers that the WebGL viewer uploads as they are.

mod edges;
mod json;
#[cfg(target_arch = "wasm32")]
mod look;
#[cfg(target_arch = "wasm32")]
mod memory;
mod pack;
#[cfg(target_arch = "wasm32")]
mod panic;
mod scene;

pub use pack::{PackedModel, Packer};
pub use scene::{Mesh, Node, Placement, Scene, DEFAULT_COLOR, IDENTITY};
