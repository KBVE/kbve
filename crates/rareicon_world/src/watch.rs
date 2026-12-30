//! A town's watch: the lookout on any building offering [`Offer::Watch`],
//! and what it sees of the realm's enemies about its town.
//!
//! The watch only sights; who goes out to a sighting is the guardians' to
//! decide, so a flare, or any other way a threat comes to be known, is one
//! more source of sightings and nothing else changes.

use bevy_math::{IVec2, Vec2};
use once_cell::race::OnceBox;

use crate::chunk::TILE_SIZE;
use crate::settlement::Offer;
use crate::sheet::NpcId;

/// How far past its town's bounds a watch sees, in tiles.
pub const SEES_BEYOND: f32 = 24.0;

/// One building keeping a town's watch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Post {
    /// Which of [`crate::settlement::settlements`] it watches over.
    pub town: usize,
    /// The middle of its roof walk, in world pixels.
    pub lookout: Vec2,
    /// What it sees, in world pixels: its town's bounds, [`SEES_BEYOND`]
    /// further every way.
    pub low: Vec2,
    /// The far corner of what it sees.
    pub high: Vec2,
}

impl Post {
    /// Whether something at `at` (world pixels) is in its sight.
    pub fn sees(&self, at: Vec2) -> bool {
        at.cmpge(self.low).all() && at.cmplt(self.high).all()
    }
}

/// Every watch in every settlement, as their rows raise them.
pub fn posts() -> &'static [Post] {
    static POSTS: OnceBox<Vec<Post>> = OnceBox::new();
    POSTS.get_or_init(|| {
        let tile = TILE_SIZE as f32;
        Box::new(
            crate::settlement::settlements()
                .iter()
                .enumerate()
                .flat_map(|(town, row)| row.lots.iter().map(move |lot| (town, row, lot)))
                .filter_map(|(town, row, lot)| {
                    let building = crate::settlement::find(lot.building)?;
                    building.offers(Offer::Watch)?;
                    let size = match lot.facing {
                        crate::structures::Side::East | crate::structures::Side::West => {
                            IVec2::new(building.size.y, building.size.x)
                        }
                        _ => building.size,
                    };
                    let beyond = Vec2::splat(SEES_BEYOND);
                    Some(Post {
                        town,
                        lookout: (lot.corner.as_vec2() + size.as_vec2() / 2.0) * tile,
                        low: (row.origin.as_vec2() - beyond) * tile,
                        high: ((row.origin + row.extent).as_vec2() + beyond) * tile,
                    })
                })
                .collect(),
        )
    })
}

/// The town whose watch sees `at`, in world pixels, if any does.
pub fn watching(at: Vec2) -> Option<crate::estate::Town> {
    let post = posts().iter().find(|post| post.sees(at))?;
    let town = crate::settlement::settlements().get(post.town)?;
    Some(crate::estate::Town::Row(town.id))
}

/// Of `bodies` (each one's id, where it is and its row), the realm's enemies
/// `post` sees, nearest its lookout first.
pub fn sighted<T: Copy>(
    post: &Post,
    bodies: impl IntoIterator<Item = (T, Vec2, NpcId)>,
) -> Vec<(T, Vec2)> {
    let mut seen: Vec<(T, Vec2)> = bodies
        .into_iter()
        .filter(|(_, at, npc)| npc.is_realms_enemy() && post.sees(*at))
        .map(|(body, at, _)| (body, at))
        .collect();
    seen.sort_by(|(_, a), (_, b)| {
        a.distance(post.lookout)
            .total_cmp(&b.distance(post.lookout))
    });
    seen
}

/// How near a guardian comes down to a threat to breathe on it, in tiles.
pub const STANDS_OFF: f32 = 5.0;
/// How far a guardian's breath reaches, in tiles.
pub const BREATH_REACHES: f32 = 8.0;
/// How often a guardian breathes on a threat, in seconds.
pub const BREATHES_EVERY: f32 = 2.0;

/// The town a creature born on `born` guards, if it is one of the realm's
/// own posted there (see [`crate::fauna::posts`]).
pub fn guards(born: IVec2) -> Option<usize> {
    let npc = crate::fauna::posts().get(&born)?;
    if !npc.sides_with_players() {
        return None;
    }
    crate::fauna::town_at((born.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32)
}

/// Where a guardian at `at` comes down to breathe on a threat at `threat`:
/// [`STANDS_OFF`] short of it, on the side it comes from.
pub fn stand_off(at: Vec2, threat: Vec2) -> Vec2 {
    threat + (at - threat).normalize_or(Vec2::X) * STANDS_OFF * TILE_SIZE as f32
}

/// Whether a guardian at `at` reaches a threat at `threat` with its breath.
pub fn in_breath(at: Vec2, threat: Vec2) -> bool {
    at.distance(threat) <= BREATH_REACHES * TILE_SIZE as f32
}

/// Which free guardians go out to which sightings: each sighting in turn, as
/// the watch sighted them, by the nearest free guardian of its town, one to a
/// sighting, leaving alone those already answered. `free` is each guardian,
/// where it is and the town it guards; `sightings` each sighting's town,
/// threat and where it is.
pub fn dispatch<G: Copy + PartialEq, T: Copy + PartialEq>(
    free: &[(G, Vec2, usize)],
    sightings: &[(usize, T, Vec2)],
    answered: &[T],
) -> Vec<(G, T)> {
    let mut sent: Vec<(G, T)> = Vec::new();
    for (town, threat, at) in sightings {
        if answered.contains(threat) || sent.iter().any(|(_, t)| t == threat) {
            continue;
        }
        let nearest = free
            .iter()
            .filter(|(guardian, _, guards)| {
                guards == town && !sent.iter().any(|(g, _)| g == guardian)
            })
            .min_by(|(_, a, _), (_, b, _)| a.distance(*at).total_cmp(&b.distance(*at)));
        if let Some((guardian, _, _)) = nearest {
            sent.push((*guardian, *threat));
        }
    }
    sent
}

#[cfg(feature = "bevy")]
pub use ecs::*;

#[cfg(feature = "bevy")]
mod ecs {
    use bevy_ecs::prelude::*;
    use bevy_math::Vec2;

    /// A watch post kept as an entity: which of [`super::posts`] it is.
    #[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Watch(pub u16);

    /// What a watch post sees: the realm's enemies about its town, nearest
    /// its lookout first, as of its last look.
    #[derive(Component, Clone, Debug, Default, PartialEq)]
    pub struct Sighted(pub Vec<(Entity, Vec2)>);

    /// A guardian gone out to a threat its town's watch sighted: which, where
    /// it was last seen, and seconds since its last breath on it.
    #[derive(Component, Clone, Copy, Debug, PartialEq)]
    pub struct Answering {
        /// The threat.
        pub threat: Entity,
        /// Where it was last seen, in world pixels.
        pub at: Vec2,
        /// Seconds since this guardian last breathed on it.
        pub breathed: f32,
    }

    /// One entity for every watch post, each seeing nothing yet.
    pub fn raise(mut commands: Commands) {
        for at in 0..super::posts().len() {
            commands.spawn((Watch(at as u16), Sighted::default()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rareford keeps one watch, from its castle gate, and it sees the
    /// realm's enemies about the town and only them, nearest first.
    #[test]
    fn rareford_keeps_its_watch_from_the_castle_gate() {
        let rareford = crate::settlement::settlements()
            .iter()
            .position(|row| row.slug == "rareford")
            .expect("Rareford");
        let posts: Vec<&Post> = posts().iter().filter(|p| p.town == rareford).collect();
        assert_eq!(posts.len(), 1, "one watch");
        let post = posts[0];
        assert_eq!(
            crate::fauna::perch_at(post.lookout),
            Some(6.0 * crate::sizing::STOREY),
            "its lookout is the roof walk over its watch room"
        );

        let slime = NpcId::of("demonic-slime");
        let near = post.lookout + Vec2::new(200.0, 0.0);
        let far = post.lookout + Vec2::new(-400.0, 0.0);
        let away = Vec2::new(-1.0e6, 0.0);
        let seen = sighted(
            post,
            [
                (1, far, slime),
                (2, near, slime),
                (3, near, NpcId::of("dragon")),
                (4, away, slime),
                (5, near, NpcId::of("glass-slime")),
            ],
        );
        assert_eq!(
            seen.iter().map(|(body, _)| *body).collect::<Vec<_>>(),
            [2, 1],
            "enemies in sight, nearest first"
        );
    }

    /// Rareford's dragon guards Rareford; a slime grown anywhere guards
    /// nothing.
    #[test]
    fn the_realms_dragon_guards_its_town() {
        let (born, _) = crate::fauna::posts().iter().next().expect("a post");
        let town = guards(*born).expect("a guardian");
        assert_eq!(crate::settlement::settlements()[town].slug, "rareford");
        assert_eq!(guards(IVec2::new(-36, -37)), None);
    }

    /// A guardian comes down short of a threat, near enough to breathe on it.
    #[test]
    fn a_guardian_lands_within_breath_of_its_threat() {
        let threat = Vec2::new(1000.0, 1000.0);
        let from = threat + Vec2::new(0.0, 2000.0);
        let spot = stand_off(from, threat);
        assert!(spot.y > threat.y, "on the side it comes from");
        assert!(in_breath(spot, threat));
        assert!(!in_breath(from, threat));
    }

    /// Each sighting goes to the nearest free guardian of its own town, one
    /// to a sighting, and none to one already answered.
    #[test]
    fn the_nearest_free_guardian_of_its_town_goes_out() {
        let free = [
            ('a', Vec2::new(0.0, 0.0), 0),
            ('b', Vec2::new(500.0, 0.0), 0),
            ('c', Vec2::new(100.0, 0.0), 1),
        ];
        let sightings = [
            (0, 1, Vec2::new(450.0, 0.0)),
            (0, 2, Vec2::new(90.0, 0.0)),
            (0, 3, Vec2::new(10.0, 0.0)),
            (1, 4, Vec2::new(0.0, 0.0)),
        ];
        assert_eq!(
            dispatch(&free, &sightings, &[]),
            [('b', 1), ('a', 2), ('c', 4)]
        );
        assert_eq!(
            dispatch(&free, &sightings, &[1]),
            [('a', 2), ('b', 3), ('c', 4)]
        );
    }
}
