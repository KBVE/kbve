//! How a companion fights, as one rule both ends run.

#[cfg(feature = "bevy")]
use bevy_ecs::prelude::Component;
use bevy_math::Vec2;
use kbve_proto::kbve::battle::v1::{BattleRegistry, SquadStanceKind, SquadStanceRule};
use once_cell::race::OnceBox;
use prost::Message;

use crate::sheet::GUARD_REACH;

/// How a player's companions go about a fight, in world pixels from their
/// place in the line, as docs/battledb's party row says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Party {
    /// How far from its post an aggressive companion goes after a foe.
    pub joins_in: f32,
    /// How far it goes after a foe that is on one of the party.
    pub answers_to: f32,
    /// How much further a foe may get before a fight already joined is let go,
    /// so one on the edge is not taken up and dropped every tick.
    pub lets_go: f32,
    /// How far from a companion somebody else in a fight may be for it to come
    /// to their help. The foe is still held to `answers_to` of its post, so a
    /// party does not string out after one; a fight of its leader's is held to
    /// this of the leader instead.
    pub assists_within: f32,
    /// Seconds a companion stays on its guard after its last blow or chase
    /// before it takes up work again. Without it a foe that stepped past the
    /// leash and back sent its party to the trees and back between every swing.
    pub stands_down: f32,
}

/// The party row, read once.
pub fn party() -> Party {
    static PARTY: OnceBox<Party> = OnceBox::new();
    *PARTY.get_or_init(|| {
        let row = battles()
            .party
            .as_ref()
            .expect("docs/battledb has no party row");
        Box::new(Party {
            joins_in: row.joins_in as f32,
            answers_to: row.answers_to as f32,
            lets_go: row.lets_go as f32,
            assists_within: row.assists_within as f32,
            stands_down: row.stands_down,
        })
    })
}

/// How close to one of the party a foe has to be to count as on them.
pub const PRESSES: f32 = GUARD_REACH * 2.0;

/// What has a foe in a fight, as far as a companion asks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Call {
    /// Nobody: it is only where it is.
    Passing,
    /// The companion itself.
    OnIt,
    /// Somebody of the realm standing here, the party's or not.
    Beside(Vec2),
    /// Its leader, standing here. Measured from the leader, since a leader
    /// fights from as far as a bolt flies and the line stands at its heel.
    Leader(Vec2),
}

/// How long since a companion last fought, which is what lets it work.
#[cfg_attr(feature = "bevy", derive(Component))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Alert {
    quiet: f32,
}

impl Default for Alert {
    /// At peace: a companion that has never fought is free to work.
    fn default() -> Self {
        Alert {
            quiet: party().stands_down,
        }
    }
}

impl Alert {
    /// Swung or gave chase: work waits from now.
    pub fn fought(&mut self) {
        self.quiet = 0.0;
    }

    /// `seconds` more without a fight.
    pub fn calm(&mut self, seconds: f32) {
        self.quiet = (self.quiet + seconds).min(party().stands_down);
    }

    /// Whether it has been quiet long enough to work.
    pub fn at_peace(&self) -> bool {
        self.quiet >= party().stands_down
    }
}

/// How one of a war's squads goes about a fight, set by its commander. Apart
/// from [`Stance`], which is a companion's by its place in a party's line and is
/// saved with it: a squad has no line to leave, and goes as one body.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SquadStance {
    /// Goes for what comes near, chases it far, and stands where it won.
    #[default]
    Aggressive,
    /// Takes up what comes close to where it was sent and comes back there.
    Guarding,
    /// Stands where it was sent and strikes only what reaches it.
    Defensive,
}

/// A [`SquadStance`] in numbers, in world pixels, from a squad's point, as its
/// docs/battledb row says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drill {
    /// How near a foe has to come to be gone for.
    pub notice: f32,
    /// How far from where it was sent a foe may be and still be gone for.
    pub leash: f32,
    /// How much further than that a foe already gone for is kept.
    pub lets_go: f32,
    /// Whether it leaves its place for a mate on the ground.
    pub tends: bool,
    /// Whether, its fight over, it walks back to where it was sent.
    pub returns: bool,
}

impl Drill {
    fn of(row: &SquadStanceRule) -> Drill {
        Drill {
            notice: row.notice as f32,
            leash: row.leash as f32,
            lets_go: row.lets_go as f32,
            tends: row.tends,
            returns: row.returns,
        }
    }
}

/// docs/battledb, decoded once for every rule read from it.
pub(crate) fn battles() -> &'static BattleRegistry {
    static BATTLES: OnceBox<BattleRegistry> = OnceBox::new();
    BATTLES.get_or_init(|| {
        Box::new(
            BattleRegistry::decode(kbve_registry::BATTLEDB)
                .expect("the baked battle registry decodes"),
        )
    })
}

/// Every stance's drill, in [`SquadStance::ALL`] order, read once.
fn drills() -> &'static [Drill; SquadStance::ALL.len()] {
    static DRILLS: OnceBox<[Drill; SquadStance::ALL.len()]> = OnceBox::new();
    DRILLS.get_or_init(|| {
        let registry = battles();
        Box::new(SquadStance::ALL.map(|stance| {
            let row = registry
                .stances
                .iter()
                .find(|row| row.kind() == stance.kind())
                .unwrap_or_else(|| panic!("no row in docs/battledb for {stance:?}"));
            Drill::of(row)
        }))
    })
}

impl SquadStance {
    /// Every stance, in the order its drill is kept.
    pub const ALL: [SquadStance; 3] = [
        SquadStance::Aggressive,
        SquadStance::Guarding,
        SquadStance::Defensive,
    ];

    fn kind(self) -> SquadStanceKind {
        match self {
            SquadStance::Aggressive => SquadStanceKind::Aggressive,
            SquadStance::Guarding => SquadStanceKind::Guarding,
            SquadStance::Defensive => SquadStanceKind::Defensive,
        }
    }

    /// Its numbers.
    pub fn drill(self) -> Drill {
        drills()[self as usize]
    }

    /// Whether, its fight over, it walks back to where it was sent.
    pub fn comes_back(self) -> bool {
        self.drill().returns
    }
}

/// Set per companion by its owner.
#[cfg_attr(feature = "bevy", derive(Component, bevy_reflect::Reflect))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Stance {
    /// Keeps its place in the line and strikes what comes within arm's reach,
    /// leaving it only to help one of the party in a fight.
    #[default]
    Defensive,
    /// Goes after what comes near the party.
    Aggressive,
}

impl Stance {
    /// The other one, for a key that flips it.
    pub fn next(self) -> Stance {
        match self {
            Stance::Defensive => Stance::Aggressive,
            Stance::Aggressive => Stance::Defensive,
        }
    }

    /// Whether it leaves its place to close on a quarry.
    pub fn chases(self) -> bool {
        self == Stance::Aggressive
    }

    /// Whether a companion at `body`, whose place in the line is `post`,
    /// answers a foe at `foe` that `call` has in a fight; `keeping` for the
    /// one it is already fighting, which is let go only past [`LETS_GO`] more.
    pub fn answers(self, body: Vec2, post: Vec2, foe: Vec2, call: Call, keeping: bool) -> bool {
        let party = party();
        let slack = if keeping { party.lets_go } else { 0.0 };
        match call {
            Call::Passing if self.chases() => post.distance(foe) <= party.joins_in + slack,
            Call::Passing => body.distance(foe) <= GUARD_REACH,
            Call::OnIt => post.distance(foe) <= party.answers_to + slack,
            Call::Beside(them) => {
                them.distance(body) <= party.assists_within + slack
                    && post.distance(foe) <= party.answers_to + slack
            }
            Call::Leader(leader) => {
                leader.distance(body) <= party.assists_within + slack
                    && leader.distance(foe) <= party.assists_within + slack
            }
        }
    }

    /// Whether answering a foe at `foe` takes a companion at `body` out of
    /// its place in the line.
    pub fn leaves_the_line(self, body: Vec2, foe: Vec2) -> bool {
        self.chases() || body.distance(foe) > GUARD_REACH
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chaser_takes_on_what_passes_near_its_post_and_lets_it_go_further_out() {
        let post = Vec2::ZERO;
        let a = Stance::Aggressive;
        let edge = Vec2::new(party().joins_in + party().lets_go / 2.0, 0.0);
        assert!(a.answers(
            post,
            post,
            Vec2::new(party().joins_in, 0.0),
            Call::Passing,
            false
        ));
        assert!(!a.answers(post, post, edge, Call::Passing, false));
        assert!(a.answers(post, post, edge, Call::Passing, true));
        assert!(!a.answers(post, post, edge * 2.0, Call::Passing, true));
        assert!(a.answers(post, post, edge * 1.5, Call::OnIt, false));
        assert!(!Stance::Defensive.chases());
        assert!(a.chases());
    }

    #[test]
    fn a_defender_answers_only_what_is_at_arms_length_or_in_a_fight() {
        let post = Vec2::ZERO;
        let off = Vec2::new(GUARD_REACH + 4.0, 0.0);
        let d = Stance::Defensive;
        assert!(d.answers(
            post,
            post,
            Vec2::new(GUARD_REACH, 0.0),
            Call::Passing,
            false
        ));
        assert!(!d.answers(post, post, off, Call::Passing, false));
        assert!(!d.answers(post, post, off, Call::Passing, true));
        assert!(d.answers(post, post, off, Call::OnIt, false));
        assert!(d.leaves_the_line(post, off));
        assert!(!d.leaves_the_line(post, Vec2::new(GUARD_REACH, 0.0)));
        assert!(Stance::Aggressive.leaves_the_line(post, post));
    }

    #[test]
    fn a_fight_beside_is_come_to_within_reach_of_the_post() {
        let post = Vec2::ZERO;
        let near = Vec2::new(80.0, 0.0);
        let far = Vec2::new(party().assists_within + 1.0, 0.0);
        for stance in [Stance::Defensive, Stance::Aggressive] {
            assert!(stance.answers(post, post, near, Call::Beside(near), false));
            assert!(!stance.answers(post, post, far, Call::Beside(far), false));
            let wide = Vec2::new(party().answers_to + 1.0, 0.0);
            assert!(!stance.answers(post, post, wide, Call::Beside(near), false));
            assert!(stance.answers(post, post, wide, Call::Beside(near), true));
            assert!(!stance.answers(post, post, wide * 2.0, Call::OnIt, true));
        }
    }

    #[test]
    fn a_leaders_fight_is_measured_from_the_leader() {
        let leader = Vec2::ZERO;
        let post = Vec2::new(-20.0, 0.0);
        let shot = Vec2::new(party().answers_to + 30.0, 0.0);
        let d = Stance::Defensive;
        assert!(!d.answers(post, post, shot, Call::Beside(leader), false));
        assert!(d.answers(post, post, shot, Call::Leader(leader), false));
        let beyond = Vec2::new(party().assists_within + 1.0, 0.0);
        assert!(!d.answers(post, post, beyond, Call::Leader(leader), false));
        assert!(d.answers(post, post, beyond, Call::Leader(leader), true));
    }

    #[test]
    fn work_waits_until_a_fight_has_been_over_a_while() {
        let mut alert = Alert::default();
        assert!(alert.at_peace());
        alert.fought();
        alert.calm(party().stands_down / 2.0);
        assert!(!alert.at_peace());
        alert.calm(party().stands_down / 2.0);
        assert!(alert.at_peace());
    }

    #[test]
    fn every_squad_stance_has_its_row_in_order() {
        for (at, stance) in SquadStance::ALL.into_iter().enumerate() {
            assert_eq!(stance as usize, at);
            let drill = stance.drill();
            assert!(drill.notice <= drill.leash, "{stance:?}");
        }
        assert!(!SquadStance::Aggressive.comes_back());
        assert!(SquadStance::Guarding.comes_back());
        assert_eq!(SquadStance::Defensive.drill().leash, 0.0);
    }

    #[test]
    fn the_party_row_holds_what_the_constants_did() {
        let party = party();
        assert_eq!(party.joins_in, 96.0);
        assert_eq!(party.answers_to, party.joins_in * 2.0);
        assert_eq!(party.lets_go, crate::TILE_SIZE as f32 * 3.0);
        assert_eq!(party.assists_within, 240.0);
        assert_eq!(party.stands_down, 2.0);
    }

    #[test]
    fn a_new_companion_defends() {
        assert_eq!(Stance::default(), Stance::Defensive);
        assert_eq!(Stance::Defensive.next().next(), Stance::Defensive);
    }
}
