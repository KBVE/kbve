//! Rules of the world that move a number one way or the other, as their
//! docs/ruledb rows say.

use kbve_proto::kbve::rule::v1::RuleRegistry;
use once_cell::race::OnceBox;
use prost::Message;

/// A rule with a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// A blow struck down from higher ground lands harder, and one struck up
    /// at it softer.
    HigherGround,
    /// A blow struck from behind lands harder.
    RearBlow,
    /// After dark, bodies notice and see less far.
    Night,
    /// A body in a wood is noticed and seen only from closer.
    WoodCover,
    /// A body wading walks slower the deeper it is in.
    Wading,
    /// In the rain, a body on damp ground walks slower.
    Rain,
    /// In a fog, bodies notice and see less far.
    Fog,
}

/// What a [`Rule`] multiplies a number by.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Share {
    /// When it goes for a body.
    pub more: f32,
    /// When it goes against one.
    pub less: f32,
}

impl Rule {
    /// Every rule, in the order its share is kept.
    pub const ALL: [Rule; 7] = [
        Rule::HigherGround,
        Rule::RearBlow,
        Rule::Night,
        Rule::WoodCover,
        Rule::Wading,
        Rule::Rain,
        Rule::Fog,
    ];

    fn slug(self) -> &'static str {
        match self {
            Rule::HigherGround => "higher-ground",
            Rule::RearBlow => "rear-blow",
            Rule::Night => "night",
            Rule::WoodCover => "wood-cover",
            Rule::Wading => "wading",
            Rule::Rain => "rain",
            Rule::Fog => "fog",
        }
    }

    /// Its share.
    pub fn share(self) -> Share {
        shares()[self as usize]
    }
}

/// Fractions of a day over which the dark comes on at dusk and lifts at dawn.
const DUSK: f32 = 0.03;

/// How far bodies notice and see at `clock`, a fraction of the day, as a share
/// of how far they do by day: [`Rule::Night`]'s `less` through the night, easing
/// over [`DUSK`] after nightfall and before the dawn is broken, so both ends
/// that read the clock agree on it.
pub fn sight_share(clock: f32) -> f32 {
    use crate::clock::{DAWN_BREAKS, NIGHT_FALLS};
    let ease = |from: f32, to: f32, at: f32| ((at - from) / (to - from)).clamp(0.0, 1.0);
    let falling = ease(NIGHT_FALLS, NIGHT_FALLS + DUSK, clock);
    let lifting = ease(DAWN_BREAKS - DUSK, DAWN_BREAKS, clock);
    let dark = match clock >= NIGHT_FALLS {
        true => falling,
        false => 1.0 - lifting,
    };
    let dark = match clock > DAWN_BREAKS && clock < NIGHT_FALLS {
        true => 0.0,
        false => dark,
    };
    1.0 - dark * (1.0 - Rule::Night.share().less)
}

/// How far a body at `at` is noticed and seen from, as a share of how far it
/// would be in the open: [`Rule::WoodCover`]'s `less` in a wood, where the
/// ground there is laid. Ground not laid yet is taken for open.
pub fn cover_share(at: bevy_math::Vec2) -> f32 {
    match crate::laid::wooded(crate::chunk::world_to_tile(at)) {
        Some(true) => Rule::WoodCover.share().less,
        _ => 1.0,
    }
}

fn shares() -> &'static [Share; Rule::ALL.len()] {
    static SHARES: OnceBox<[Share; Rule::ALL.len()]> = OnceBox::new();
    SHARES.get_or_init(|| {
        let registry =
            RuleRegistry::decode(kbve_registry::RULEDB).expect("the baked rule registry decodes");
        Box::new(Rule::ALL.map(|rule| {
            let row = registry
                .rules
                .iter()
                .find(|row| row.r#ref == rule.slug())
                .unwrap_or_else(|| panic!("no row in docs/ruledb for {}", rule.slug()));
            Share {
                more: row.more,
                less: row.less,
            }
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_night_shortens_sight_and_eases_in_and_out() {
        use crate::clock::{DAWN_BREAKS, NIGHT_FALLS};
        let night = Rule::Night.share().less;
        assert!(night < 1.0);
        assert_eq!(sight_share(0.5), 1.0, "noon is not light");
        assert_eq!(sight_share(0.0), night);
        assert_eq!(sight_share(NIGHT_FALLS), 1.0, "it fell at a stroke");
        let falling = sight_share(NIGHT_FALLS + DUSK / 2.0);
        assert!(falling < 1.0 && falling > night);
        assert_eq!(sight_share(NIGHT_FALLS + DUSK), night);
        let lifting = sight_share(DAWN_BREAKS - DUSK / 2.0);
        assert!(lifting < 1.0 && lifting > night);
        assert_eq!(sight_share(DAWN_BREAKS), 1.0);
    }

    /// A tile in a wood and one in the open, on ground laid for the asking.
    pub(crate) fn a_wood_and_the_open() -> (bevy_math::Vec2, bevy_math::Vec2) {
        use crate::chunk::{CHUNK_TILES, ChunkCoord, TILE_SIZE};
        use bevy_math::IVec2;
        let centre = |tile: IVec2| (tile.as_vec2() + 0.5) * TILE_SIZE as f32;
        for n in 0..64 {
            let at = ChunkCoord(IVec2::new(n % 8 - 4, n / 8 - 4) * 2);
            let patch = std::sync::Arc::new(crate::height::Patch::of(at));
            let tiles = (0..CHUNK_TILES as i32).flat_map(|y| {
                (0..CHUNK_TILES as i32).map(move |x| at.origin_tile() + IVec2::new(x, y))
            });
            let wood = tiles.clone().find(|tile| patch.wooded(*tile) == Some(true));
            let open = tiles
                .clone()
                .find(|tile| patch.wooded(*tile) == Some(false));
            if let (Some(wood), Some(open)) = (wood, open) {
                let mut left = vec![patch];
                while !left.is_empty() {
                    left = crate::laid::lay(left);
                }
                return (centre(wood), centre(open));
            }
        }
        panic!("no chunk near the origin has a wood and open ground both");
    }

    #[test]
    fn a_body_in_a_wood_is_seen_from_closer() {
        let (wood, open) = a_wood_and_the_open();
        assert_eq!(cover_share(wood), Rule::WoodCover.share().less);
        assert_eq!(cover_share(open), 1.0);
        assert!(Rule::WoodCover.share().less < 1.0);
    }

    #[test]
    fn every_rule_has_its_row_in_order() {
        for (at, rule) in Rule::ALL.into_iter().enumerate() {
            assert_eq!(rule as usize, at);
            let share = rule.share();
            assert!(share.more >= 1.0 && share.less <= 1.0, "{rule:?}");
        }
    }
}
