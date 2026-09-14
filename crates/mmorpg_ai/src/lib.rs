//! NPC decision-making for the mmorpg, shared by the client and the dedicated
//! server.
//!
//! Everything here is pure: positions and health in, actions and directions
//! out. No ECS, no physics, no renderer, no networking. That is the point --
//! the client runs this to predict what a dummy is about to do and the server
//! runs it to decide what a dummy actually did, and the two agreeing is not
//! something a second implementation could be trusted to deliver.
//!
//! What is deliberately *not* here: spawning, routing against a live nav grid,
//! and applying the result to a body. Those need a world to act on, so they
//! stay with whichever end owns that world.
#![deny(missing_docs)]

pub mod brain;
pub mod nav;
pub mod steering;
pub mod tuning;

pub use brain::{DummyBrain, DummyView, NpcAction};
pub use steering::{planar, separation};
