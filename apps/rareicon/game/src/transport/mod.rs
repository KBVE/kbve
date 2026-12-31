//! What carries a body from one place to another. The airship is a vehicle
//! the world crate moves on its own clock, and this draws it; the boats are
//! drawn ahead of the sea they are for, and only a dev hook moves them.

pub mod airship;
pub mod boat;
pub mod livery;
