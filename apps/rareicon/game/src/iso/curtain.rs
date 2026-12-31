//! A [`super::Broad`] card kept wholly to one side of every curtain wall it
//! crosses on the screen. A card is one depth across its whole width, and a
//! run's depth changes along it, the run being diagonal to the screen, and up
//! it, a storey sorted at each floor: a dragon's wings across one were half in
//! front of the stone and half behind it.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use rareicon_world::structures::STOREY;

use super::view;

/// A run of curtain wall as a card is weighed against it: its footprint in
/// world tiles, and the ground it stands on and the top of its crenels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Curtain {
    pub low: Vec2,
    pub high: Vec2,
    pub ground: f32,
    pub top: f32,
}

/// How far over a walk its crenels stand, in tiles.
const CRENELS: f32 = 1.0;

/// How far past a run's nearest or farthest point a card is kept, in scene
/// units: past the crenels' stand off the face and every tie a piece is
/// drawn nearer by.
const CLEAR: f32 = 0.5;

/// How far from a card's feet, in tiles, a run is weighed against it: past
/// the half of the widest card that is not the feet.
const REACH: f32 = 24.0;

impl Curtain {
    fn of(wall: &rareicon_world::settlement::Wall) -> Self {
        let low = wall.low.as_vec2();
        let high = low + wall.size.as_vec2();
        let ground = super::ground_at((low + high) / 2.0);
        let crenels = if wall.walk { CRENELS } else { 0.0 };
        Curtain {
            low,
            high,
            ground,
            top: ground + f32::from(wall.storeys) * STOREY + crenels,
        }
    }

    /// `nearer` for a card standing on `feet`, in world tiles, whose middle
    /// before it is brought nearer is `middle` and whose half size is
    /// `half`, both in scene units: in front of all of this run that it
    /// covers, unless it is beyond the run, and then behind all of it but
    /// never past `floor`, where the ground behind its feet would cover it.
    pub(crate) fn aside(
        &self,
        feet: Vec2,
        middle: Vec3,
        half: Vec2,
        nearer: f32,
        floor: f32,
    ) -> f32 {
        let Some((far, near)) = self.covered(middle, half) else {
            return nearer;
        };
        let depth = middle.dot(view() * Vec3::Z);
        match self.beyond(feet) {
            true => nearer.min((far - CLEAR - depth).max(floor)),
            false => nearer.max(near + CLEAR - depth),
        }
    }

    /// Whether the line from `feet` to the camera along the ground meets
    /// this run, or would off its nearer end. Over it is not beyond it.
    fn beyond(&self, feet: Vec2) -> bool {
        let ground = |v: Vec3| Vec2::new(v.x, -v.z).normalize();
        let (across, toward) = (ground(view() * Vec3::X), ground(view() * Vec3::Z));
        let corners = [
            self.low,
            Vec2::new(self.high.x, self.low.y),
            Vec2::new(self.low.x, self.high.y),
            self.high,
        ];
        let (least, most) = corners
            .iter()
            .map(|corner| corner.dot(across))
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), s| {
                (a.min(s), b.max(s))
            });
        let at = across * feet.dot(across).clamp(least, most);
        let mut farthest = f32::NEG_INFINITY;
        for axis in 0..2 {
            let step = toward[axis];
            if step.abs() < 1e-6 {
                continue;
            }
            let (a, b) = (
                (self.low[axis] - at[axis]) / step,
                (self.high[axis] - at[axis]) / step,
            );
            farthest = farthest.max(a.min(b));
        }
        feet.dot(toward) < farthest
    }

    /// The farthest and the nearest depth toward the camera of what of this
    /// run falls inside a card's rect on the screen, if any does: the
    /// farthest as each storey is sorted at its floor, taken at the ground
    /// under it; the nearest at its true height. Each is a corner of the run
    /// cut by the rect, so every three of the ten planes bounding that are
    /// met, in world tiles across, up and height.
    fn covered(&self, middle: Vec3, half: Vec2) -> Option<(f32, f32)> {
        let tiles = |v: Vec3| Vec3::new(v.x, -v.z, v.y);
        let (right, up, back) = (view() * Vec3::X, view() * Vec3::Y, view() * Vec3::Z);
        let (across, upward) = (middle.dot(right), middle.dot(up));
        let (right, up, toward) = (tiles(right), tiles(up), tiles(back));
        let planes = [
            (Vec3::NEG_X, -self.low.x),
            (Vec3::X, self.high.x),
            (Vec3::NEG_Y, -self.low.y),
            (Vec3::Y, self.high.y),
            (Vec3::NEG_Z, -self.ground),
            (Vec3::Z, self.top),
            (-right, half.x - across),
            (right, across + half.x),
            (-up, half.y - upward),
            (up, upward + half.y),
        ];
        let floored = Vec3::new(toward.x, toward.y, 0.0);
        let mut seen: Option<(f32, f32)> = None;
        for i in 0..planes.len() {
            for j in i + 1..planes.len() {
                for k in j + 1..planes.len() {
                    let normals =
                        Mat3::from_cols(planes[i].0, planes[j].0, planes[k].0).transpose();
                    if normals.determinant().abs() < 1e-6 {
                        continue;
                    }
                    let at = normals.inverse() * Vec3::new(planes[i].1, planes[j].1, planes[k].1);
                    if planes
                        .iter()
                        .any(|(normal, most)| normal.dot(at) > most + 1e-3)
                    {
                        continue;
                    }
                    let far = floored.dot(at) + self.ground * toward.z;
                    let near = toward.dot(at);
                    seen = Some(seen.map_or((far, near), |(f, n)| (f.min(far), n.max(near))));
                }
            }
        }
        seen
    }
}

/// Every run a broad card has come near, each measured once.
#[derive(Default)]
pub(crate) struct Curtains(HashMap<u16, Curtain>);

impl Curtains {
    /// [`Curtain::aside`] for every run near `feet`, in world tiles.
    pub(crate) fn aside(
        &mut self,
        feet: Vec2,
        middle: Vec3,
        half: Vec2,
        mut nearer: f32,
        floor: f32,
    ) -> f32 {
        for run in rareicon_world::structures::runs() {
            let low = run.wall.low.as_vec2();
            let high = low + run.wall.size.as_vec2();
            if (low - feet).max(feet - high).max(Vec2::ZERO).length() > REACH {
                continue;
            }
            let curtain = *self
                .0
                .entry(run.id)
                .or_insert_with(|| Curtain::of(run.wall));
            nearer = curtain.aside(feet, middle, half, nearer, floor);
        }
        nearer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A run along x, two tiles thick from y 10, two storeys and a walk high.
    fn run() -> Curtain {
        Curtain {
            low: Vec2::new(0.0, 10.0),
            high: Vec2::new(40.0, 12.0),
            ground: 0.0,
            top: 7.0,
        }
    }

    /// The middle of a card six scene units on a side standing on `feet`,
    /// in world tiles, carried `up` scene units up the screen.
    fn card(feet: Vec2, up: f32) -> (Vec3, Vec2) {
        (
            super::super::scene(feet, 0.0) + view() * Vec3::Y * up,
            Vec2::splat(3.0),
        )
    }

    fn depth(at: Vec3) -> f32 {
        at.dot(view() * Vec3::Z)
    }

    #[test]
    fn a_card_beyond_a_run_it_crosses_is_drawn_behind_all_of_it() {
        let wall = run();
        let feet = Vec2::new(20.0, 13.0);
        let (middle, half) = card(feet, 3.0);
        // As near as a low-flying dragon's overhang and height bring it.
        let nearer = wall.aside(feet, middle, half, 8.0, f32::NEG_INFINITY);
        let (far, _) = wall.covered(middle, half).expect("it crosses the run");
        assert!(depth(middle) + nearer < far, "drawn in front of the stone");
    }

    #[test]
    fn a_card_beyond_a_run_is_never_taken_under_the_ground() {
        let wall = run();
        let feet = Vec2::new(20.0, 13.0);
        let (middle, half) = card(feet, 3.0);
        assert_eq!(wall.aside(feet, middle, half, 8.0, -0.25), -0.25);
    }

    #[test]
    fn a_card_over_a_run_is_drawn_in_front_of_all_of_it() {
        let wall = run();
        let feet = Vec2::new(20.0, 11.0);
        let (middle, half) = card(feet, 6.0);
        let nearer = wall.aside(feet, middle, half, 0.0, 0.0);
        let (_, near) = wall.covered(middle, half).expect("it crosses the run");
        assert!(depth(middle) + nearer > near);
    }

    #[test]
    fn a_card_before_a_run_is_drawn_in_front_of_all_of_it() {
        let wall = run();
        let feet = Vec2::new(20.0, 8.0);
        let (middle, half) = card(feet, 3.0);
        let nearer = wall.aside(feet, middle, half, 0.0, 0.0);
        let (_, near) = wall.covered(middle, half).expect("it crosses the run");
        assert!(depth(middle) + nearer > near);
        assert_eq!(
            wall.aside(feet, middle, half, 100.0, 0.0),
            100.0,
            "nor pulled back"
        );
    }

    #[test]
    fn a_card_clear_of_a_run_on_the_screen_keeps_its_depth() {
        let wall = run();
        let feet = Vec2::new(20.0, 30.0);
        let (middle, half) = card(feet, 40.0);
        assert!(wall.covered(middle, half).is_none());
        assert_eq!(wall.aside(feet, middle, half, 8.0, 0.0), 8.0);
    }

    #[test]
    fn off_the_far_end_of_a_run_is_not_beyond_it() {
        let wall = run();
        assert!(wall.beyond(Vec2::new(20.0, 14.0)));
        assert!(!wall.beyond(Vec2::new(20.0, 11.0)));
        assert!(!wall.beyond(Vec2::new(20.0, 8.0)));
        // North-east of its east end, the camera's line runs past it.
        assert!(!wall.beyond(Vec2::new(46.0, 16.0)));
        // North-west of its west end, the line runs into it.
        assert!(wall.beyond(Vec2::new(-1.0, 14.0)));
    }
}
