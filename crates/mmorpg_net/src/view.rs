//! A commander's view, which is not where any body stands: the one thing a
//! client says about what it wants sent to it.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// World pixels each way from the field's middle that a commander's view may
/// stand. Past it a view is held at the edge, by the server and not this end.
pub const FIELD_REACH: f32 = 4096.0;

/// Where a commander's view stands on the ground. Only the middle: how much is
/// seen round it is the server's to say, and outside a war this is ignored.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct ViewAt {
    /// The middle of the view, in world pixels.
    pub at: Vec2,
}
