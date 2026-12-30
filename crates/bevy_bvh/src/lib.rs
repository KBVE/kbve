//! Rays against what is drawn, over trees built off the frame. Opt a thing in
//! with [`Traced`], add [`BvhPlugin`], ask with [`SceneRays`].

mod mesh;
mod plugin;
mod scene;

pub use mesh::{MeshHit, MeshTree, NoTriangles, Triangles};
pub use plugin::{BvhPlugin, BvhSystems, MeshTrees, Scene, SceneRays, Traced};
pub use scene::{Placed, SceneHit, SceneTree, Shape};
