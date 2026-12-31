//! A finger on a panel with more rows than it shows: moved up or down it
//! scrolls them, and only lifted or moved sideways does it press.

use bevy::prelude::*;

use super::drag::CARRIED_OFF;

#[derive(Resource, Default, Clone, Copy, PartialEq, Debug)]
pub enum Swipe {
    #[default]
    Idle,
    Resting {
        touch: u64,
        body: Entity,
    },
    /// In UI units: where the finger is, and how far it scrolled this frame.
    Scrolling {
        touch: u64,
        body: Entity,
        at: f32,
        by: f32,
    },
    /// For one frame, at the window position the finger landed on.
    Press(Vec2),
}

impl Swipe {
    pub(crate) fn next(self, touches: &Touches, scale: &UiScale) -> Swipe {
        let (Swipe::Resting { touch, body } | Swipe::Scrolling { touch, body, .. }) = self else {
            return Swipe::Idle;
        };
        let down = touches.get_pressed(touch);
        let Some(finger) = down.or_else(|| touches.get_released(touch)) else {
            return Swipe::Idle;
        };
        let was = match self {
            Swipe::Scrolling { at, .. } => at,
            _ => {
                let moved = finger.distance() / scale.0;
                let still = moved.length() < CARRIED_OFF;
                let sideways = moved.x.abs() >= moved.y.abs();
                match (still, down.is_some()) {
                    (true, true) => return self,
                    (true, false) => return Swipe::Press(finger.start_position()),
                    (false, true) if sideways => return Swipe::Press(finger.start_position()),
                    (false, false) if sideways => return Swipe::Idle,
                    _ => finger.start_position().y / scale.0,
                }
            }
        };
        let at = finger.position().y / scale.0;
        Swipe::Scrolling {
            touch,
            body,
            at,
            by: was - at,
        }
    }

    pub(crate) fn rests(&self, finger: u64) -> bool {
        matches!(self, Swipe::Resting { touch, .. } if *touch == finger)
    }

    pub(crate) fn scrolls(&self, finger: u64) -> bool {
        matches!(self, Swipe::Scrolling { touch, .. } if *touch == finger)
    }

    /// Whether a finger is down that has not turned out a press.
    pub(crate) fn waits(&self) -> bool {
        matches!(self, Swipe::Resting { .. } | Swipe::Scrolling { .. })
    }

    pub(super) fn scrolled(&self) -> Option<(Entity, f32)> {
        match *self {
            Swipe::Scrolling { body, by, .. } if by != 0.0 => Some((body, by)),
            _ => None,
        }
    }
}
