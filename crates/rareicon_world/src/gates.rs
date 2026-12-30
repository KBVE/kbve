//! The gates that move a body between two distant points, and where each one
//! leads.
//!
//! Unlike everything else here these are placed rather than generated: two
//! posts on a const table. They live in this crate anyway, and for the reason
//! the crate exists -- stepping through one is a claim the server has to rule
//! on, and it cannot rule on a table it does not have. A gate the two ends
//! disagree about is a player who arrives somewhere nobody else saw them go.

use bevy_math::{IVec2, Vec2};

use crate::chunk::TILE_SIZE;
use crate::view::{DRAWN, View};

/// Where a body lands relative to the gate it arrives at: below the mouth, on
/// the stairs, facing out. Arriving *on* the post would put it inside the
/// mound.
pub const ARRIVE: Vec2 = Vec2::new(0.0, -46.0);

/// One end of the pair.
pub struct Post {
    /// Where the gate itself stands.
    pub stands: Vec2,
    /// What the far side is called, for the notice on arrival.
    pub named: &'static str,
}

/// Each gate leads to the next, and the last back to the first.
///
/// The far one is well outside anything streamed around the spawn, which is
/// the point of it.
pub const POSTS: [Post; 2] = [
    Post {
        stands: Vec2::new(0.0, 72.0),
        named: "the Long Field",
    },
    Post {
        stands: Vec2::new(1536.0, 1024.0),
        named: "the Meadow",
    },
];

/// One ellipse of a gate's footprint, offset from where the gate stands. A
/// mound is several so the stairs between them stay open.
pub struct Footing {
    /// Where the ellipse sits, as an offset from the gate's post.
    pub at: Vec2,
    /// Half-extents in world units.
    pub half: Vec2,
}

impl Footing {
    /// Where its middle is from the gate's post. The table is traced across and
    /// up the gate's picture, which is the ground's own axes looking straight
    /// down and an eighth of a turn round looking at the diamond, where the
    /// picture stands facing the viewer.
    pub fn centre(&self, view: View) -> Vec2 {
        view.ground(self.on_the_ground(self.at, view))
    }

    /// Its half-extents along its own axes, in world units.
    pub fn half(&self, view: View) -> Vec2 {
        self.on_the_ground(self.half, view)
    }

    /// Picture pixels as ground: across the picture a world pixel is
    /// [`View::stretch`] of them, up it one.
    fn on_the_ground(&self, picture: Vec2, view: View) -> Vec2 {
        Vec2::new(picture.x / view.stretch(), picture.y)
    }

    /// An offset on the ground from its middle, along its own axes.
    pub fn across(&self, off: Vec2, view: View) -> Vec2 {
        view.screen(off)
    }

    /// `off` from the gate's post in units of the footing grown by `feet`:
    /// shorter than one is inside it. Growing the footprint by the walker's
    /// feet turns shape overlap into a point-in-ellipse test.
    fn unit(&self, off: Vec2, feet: f32, view: View) -> Vec2 {
        let half = self.half(view) + Vec2::splat(feet);
        self.across(off - self.centre(view), view) / half
    }
}

/// Traced off the strip: canvas pixels as offsets from the ground the mound
/// covers, y flipped. Rock and mouth are solid; the stairs between them are
/// left open.
///
/// Here rather than with the art for the reason the table above is here: a
/// body the server walks -- a companion, a beast -- is kept out of the mound
/// by whoever walks it, and the server cannot keep a body out of rock it does
/// not have. Drawing it is still the client's business.
pub const MOUND: [Footing; 4] = [
    // Left outcrop, canvas x 16-71.
    Footing {
        at: Vec2::new(-53.0, 8.0),
        half: Vec2::new(28.0, 24.0),
    },
    // Right outcrop, canvas x 121-177.
    Footing {
        at: Vec2::new(53.0, 8.0),
        half: Vec2::new(28.0, 24.0),
    },
    // Rock behind the gate, canvas y 45-70; closes the way round the back.
    Footing {
        at: Vec2::new(-4.0, 38.0),
        half: Vec2::new(67.0, 14.0),
    },
    // The mouth: the ring spans canvas x 64-127 and meets the ground at row 80.
    // Only a step deep, so the player can stand on the top stair.
    Footing {
        at: Vec2::new(0.0, 18.0),
        half: Vec2::new(30.0, 6.0),
    },
];

/// Index of the mouth footing in [`MOUND`].
pub const MOUTH: usize = 3;

/// Where a body with footprint `feet` standing at `at` is pushed to so it is
/// clear of every gate's mound, or `at` where it is already clear.
///
/// The deepest overlap wins rather than the first, and the answer is fed back
/// in: the footings overlap each other, so coming out of the mouth puts a body
/// inside the outcrop beside it, and one pass leaves it in the rock it was
/// pushed into. Bounded rather than looped to clear, because both ends run
/// this and a rule that runs until it is happy is a rule that can disagree
/// about how long that took.
pub fn clear_of_mounds(at: Vec2, feet: f32, view: View) -> Vec2 {
    let mut out = at;
    for _ in 0..PUSHES {
        let Some(next) = out_of_deepest(out, feet, view) else {
            break;
        };
        out = next;
    }
    out
}

/// How many times [`clear_of_mounds`] feeds its answer back in. Four covers a
/// body in the corner where the mouth meets an outcrop, which is the worst
/// the table holds.
const PUSHES: usize = 4;

/// Out of the one footing `at` is furthest inside, or `None` when it is clear
/// of all of them.
///
/// Scaled out to the edge rather than stepped along a normal, so the direction
/// cannot flip near the middle.
fn out_of_deepest(at: Vec2, feet: f32, view: View) -> Option<Vec2> {
    let mut worst: Option<(Vec2, f32)> = None;
    for post in POSTS.iter() {
        for footing in MOUND.iter() {
            let centre = post.stands + footing.centre(view);
            let half = footing.half(view) + Vec2::splat(feet);
            let unit = footing.unit(at - post.stands, feet, view);
            let away = unit.length();
            if away >= 1.0 || away == 0.0 {
                continue;
            }
            if worst.is_none_or(|(_, deepest)| away < deepest) {
                worst = Some((centre + view.ground(unit / away * half), away));
            }
        }
    }
    worst.map(|(out, _)| out)
}

/// Whether the middle of `tile` is in a gate's rock where every client draws
/// it, for the router: a route laid through the mound is walked into the rock
/// [`clear_of_mounds`] holds a body out of, and stops there.
pub fn covers(tile: IVec2) -> bool {
    let middle = (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32;
    POSTS.iter().any(|post| {
        let off = middle - post.stands;
        off.length_squared() < REACHES * REACHES
            && MOUND
                .iter()
                .any(|footing| footing.unit(off, 0.0, DRAWN).length() < 1.0)
    })
}

/// Further from its post than any footing reaches where it is drawn.
const REACHES: f32 = 128.0;

/// Where stepping through the gate at `which` puts a body.
pub fn goes_to(which: usize) -> Vec2 {
    let far = &POSTS[(which + 1) % POSTS.len()];
    far.stands + ARRIVE
}

/// What the far side of the gate at `which` is called.
pub fn leads_to(which: usize) -> &'static str {
    POSTS[(which + 1) % POSTS.len()].named
}

/// The gate a body at `standing` is close enough to step through, if any.
///
/// The nearest rather than the first, so two gates within reach of each other
/// could never send a body to the further one's destination.
pub fn within(standing: Vec2, reach: f32) -> Option<usize> {
    POSTS
        .iter()
        .enumerate()
        .map(|(which, post)| (which, post.stands.distance(standing)))
        .filter(|(_, away)| *away <= reach)
        .min_by(|(_, one), (_, other)| one.total_cmp(other))
        .map(|(which, _)| which)
}

#[cfg(test)]
mod mound_tests {
    use super::*;

    /// The walker's footprint, as `mmorpg_net::dim2::FEET` has it. Named here
    /// so this crate's tests do not depend on the one that walks.
    const FEET: f32 = 3.5;

    fn inside_any(at: Vec2, feet: f32) -> bool {
        inside_any_seen(at, feet, View::Overhead)
    }

    fn inside_any_seen(at: Vec2, feet: f32, view: View) -> bool {
        POSTS.iter().any(|post| {
            MOUND.iter().any(|footing| {
                let half = footing.half(view) + Vec2::splat(feet);
                let off = at - (post.stands + footing.centre(view));
                (footing.across(off, view) / half).length() < 1.0
            })
        })
    }

    /// The case that happens: a body walks into the mound a step at a time.
    /// It is never rescued from the middle of the rock, because nothing puts
    /// it there -- the walk rule moves it a fraction of a tile per tick.
    #[test]
    fn a_body_walking_into_the_rock_is_stopped_by_it() {
        let post = &POSTS[0];
        // Head-on at the back rock, from the open ground north of it.
        let mut at = post.stands + Vec2::new(-4.0, 200.0);
        for _ in 0..400 {
            at = clear_of_mounds(at + Vec2::new(0.0, -1.0), FEET, View::Overhead);
            assert!(
                !inside_any(at, FEET - 0.01),
                "a body walked into the rock and stayed in it, at {at}"
            );
        }
        assert!(
            at.y > post.stands.y + MOUND[2].at.y,
            "a body walked through the rock behind the gate, to {at}"
        );
    }

    #[test]
    fn open_ground_is_left_alone() {
        // Far from either post, which is most of the world.
        let open = Vec2::new(400.0, -400.0);
        assert_eq!(clear_of_mounds(open, FEET, View::Overhead), open);
    }

    /// Looking at the diamond the gate's picture stands facing the viewer, so
    /// its rock lies across the screen: where the flat view's right outcrop
    /// was is open grass there, and the outcrop is a step up the screen.
    #[test]
    fn the_diamond_finds_the_rock_where_it_is_drawn() {
        let post = POSTS[0].stands;
        let right = &MOUND[1];
        assert!(inside_any_seen(
            post + right.centre(View::Diamond),
            FEET,
            View::Diamond
        ));
        assert!(!inside_any_seen(post + right.at, FEET, View::Diamond));
        assert_eq!(
            clear_of_mounds(post + ARRIVE, FEET, View::Diamond),
            post + ARRIVE,
            "a traveller lands in the rock"
        );
    }

    #[test]
    fn a_body_walking_into_the_diamond_rock_is_stopped_by_it() {
        let post = &POSTS[0];
        let up = View::Diamond.ground(Vec2::Y);
        // Head-on at the back rock, along its middle.
        let back = MOUND[2].centre(View::Diamond);
        let mut at = post.stands + back - up * back.dot(up) + up * 200.0;
        for _ in 0..400 {
            at = clear_of_mounds(at - up, FEET, View::Diamond);
            assert!(
                !inside_any_seen(at, FEET - 0.01, View::Diamond),
                "a body walked into the rock and stayed in it, at {at}"
            );
        }
        let behind = MOUND[2].centre(View::Diamond).dot(up);
        assert!(
            (at - post.stands).dot(up) > behind,
            "a body walked through the rock behind the gate, to {at}"
        );
    }

    /// The router's rock is the rock a body is held out of: every tile it
    /// covers is in the mound, the stairs are not, and the cheap reject in
    /// front of it never skips a footing.
    #[test]
    fn the_router_knows_the_rock_the_walk_keeps_out_of() {
        let post = POSTS[0].stands;
        let tile = TILE_SIZE as f32;
        let covered: Vec<IVec2> = (-12..=12)
            .flat_map(|y| {
                (-12..=12).map(move |x| crate::chunk::world_to_tile(post) + IVec2::new(x, y))
            })
            .filter(|at| covers(*at))
            .collect();
        assert!(covered.len() > 10, "the router sees almost no rock");
        for at in &covered {
            let middle = (at.as_vec2() + Vec2::splat(0.5)) * tile;
            assert!(inside_any_seen(middle, 0.0, DRAWN), "{at} is no rock");
        }
        assert!(
            !covers(crate::chunk::world_to_tile(post + ARRIVE)),
            "the stairs are shut"
        );
        for footing in &MOUND {
            for turn in 0..64 {
                let angle = turn as f32 / 64.0 * std::f32::consts::TAU;
                let edge = footing.centre(DRAWN)
                    + DRAWN.ground(Vec2::from_angle(angle) * footing.half(DRAWN));
                assert!(edge.length() < REACHES, "{edge} is past the reach");
            }
        }
    }

    #[test]
    fn the_stairs_stay_open() {
        // Below the mouth, where `ARRIVE` puts a body: it has to be able to
        // stand there or a gate would push out whoever came through it.
        let standing = POSTS[0].stands + ARRIVE;
        assert_eq!(
            clear_of_mounds(standing, FEET, View::Overhead),
            standing,
            "the way in is blocked"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pair leads back and forth rather than to itself, or stepping through
    /// would land a body where it already was.
    #[test]
    fn a_gate_leads_to_the_other_one() {
        assert_eq!(goes_to(0), POSTS[1].stands + ARRIVE);
        assert_eq!(goes_to(1), POSTS[0].stands + ARRIVE);
        assert_eq!(leads_to(0), POSTS[1].named);
    }

    /// And the two are far enough apart that arriving at one is nowhere near
    /// the other, or a hop would be a step.
    #[test]
    fn the_two_ends_are_a_journey_apart() {
        let apart = POSTS[0].stands.distance(POSTS[1].stands);
        assert!(apart > 1000.0, "the gates are {apart} apart");
    }

    #[test]
    fn only_a_gate_you_are_standing_at_can_be_stepped_through() {
        assert_eq!(within(POSTS[0].stands, 34.0), Some(0));
        assert_eq!(
            within(POSTS[1].stands + Vec2::new(0.0, -20.0), 34.0),
            Some(1)
        );
        assert_eq!(within(Vec2::new(400.0, 400.0), 34.0), None);
    }
}
