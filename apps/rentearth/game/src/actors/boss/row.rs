//! How a boss fights, read from its npcdb row: its stats and behaviour, its
//! abilities with the share of its health each opens at
//! (`intent_weights.hp_threshold`), and in `extensions`, under `rentearth.`,
//! where it is found, what it wears and each ability's timings.

use bevy::prelude::*;
use kbve_proto::kbve::common::v1::extension::Value;
use kbve_proto::kbve::npc::v1::{Npc, NpcTypeFlag};

/// What an ability does, by its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A burst of bolts down a line shown first.
    Burst,
    /// Marks on the floor that go up once they fill.
    Field,
    /// A ring running out over the floor, jumped or rolled through.
    Wave,
    /// Gone from one place and stood at another.
    Blink,
}

impl Kind {
    fn named(id: &str) -> Option<Self> {
        match id {
            "packet-burst" => Some(Self::Burst),
            "null-field" => Some(Self::Field),
            "overflow" => Some(Self::Wave),
            "blink" => Some(Self::Blink),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Move {
    pub kind: Kind,
    pub id: String,
    pub name: String,
    /// What each strike of it takes off.
    pub amount: f32,
    pub weight: f32,
    /// The share of its health at or under which it is used.
    pub opens: f32,
    /// Seconds it is shown coming.
    pub windup: f32,
    /// Metres from its middle it reaches.
    pub radius: f32,
    /// Metres a second what it sends goes.
    pub speed: f32,
    /// Bolts in a burst, marks in a field.
    pub count: u32,
}

#[derive(Clone, Debug)]
pub struct Fighter {
    pub row: String,
    pub name: String,
    pub level: i32,
    /// Where it is found, in the city's frame.
    pub at: Vec3,
    /// As [`crate::items::gear::Wears::parse`] reads it, and the character
    /// it is, if not the one every figure is by default.
    pub wears: Option<String>,
    pub cast: Option<String>,
    /// Of each blow, the share that gets through its defense.
    pub taken: f32,
    pub aggro: f32,
    pub arena: f32,
    /// Metres it keeps off whoever it fights.
    pub keeps: f32,
    pub walk: f32,
    pub run: f32,
    /// Seconds between one ability and the next.
    pub every: f32,
    /// The share of its health it is enraged at, and by how much.
    pub enrage: (f32, f32),
    pub moves: Vec<Move>,
    /// Shares of its health it goes on to its next stage at, highest first.
    pub stages: Vec<f32>,
}

/// Defense at which half of a blow gets through.
const HALVED: f32 = 100.0;

impl Fighter {
    /// A row's, if it is a boss with a place in the city to be found at.
    pub fn of(row: &str) -> Option<Self> {
        Self::read(crate::base::rows::npc(row)?)
    }

    fn read(npc: &Npc) -> Option<Self> {
        if npc.type_flags & NpcTypeFlag::Boss as i32 == 0 {
            return None;
        }
        let extension = |key: &str| {
            let key = format!("rentearth.{key}");
            let found = npc.extensions.iter().find(|e| e.key == key)?;
            found.value.as_ref()
        };
        let number = |key: &str| match extension(key)? {
            Value::FloatValue(v) => Some(*v as f32),
            Value::IntValue(v) => Some(*v as f32),
            _ => None,
        };
        let said = |key: &str| match extension(key)? {
            Value::StringValue(said) => Some(said.clone()),
            _ => None,
        };
        let at = said("at")?;
        let at: Vec<f32> = at.split_whitespace().flat_map(str::parse).collect();
        let [x, y, z] = at[..] else {
            return None;
        };
        let stats = npc.stats.as_ref()?;
        let traits = npc.behavior.clone().unwrap_or_default();
        let spatial = npc.spatial.unwrap_or_default();
        let moves: Vec<Move> = npc
            .abilities
            .iter()
            .filter_map(|ability| {
                let kind = Kind::named(&ability.id)?;
                let intent = npc
                    .intent_weights
                    .iter()
                    .find(|i| i.ability_id == ability.id);
                let of = |what: &str| number(&format!("{}.{what}", ability.id));
                Some(Move {
                    kind,
                    id: ability.id.clone(),
                    name: ability.name.clone(),
                    amount: stats.attack as f32 * ability.power.unwrap_or(0) as f32 / 100.0,
                    weight: intent.map_or(1.0, |i| i.weight),
                    opens: intent.and_then(|i| i.hp_threshold).unwrap_or(1.0),
                    windup: of("windup").unwrap_or(1.0),
                    radius: of("radius").unwrap_or(3.0),
                    speed: of("speed").unwrap_or(12.0),
                    count: of("count").unwrap_or(1.0) as u32,
                })
            })
            .collect();
        let enrage = (
            traits.enrage_threshold.unwrap_or(0.0),
            traits.enrage_multiplier.unwrap_or(1.0),
        );
        let mut stages: Vec<f32> = moves.iter().map(|m| m.opens).chain([enrage.0]).collect();
        stages.retain(|share| *share > 0.0 && *share < 1.0);
        stages.sort_by(|a, b| b.total_cmp(a));
        stages.dedup();
        Some(Self {
            row: npc.r#ref.clone(),
            name: npc.name.clone(),
            level: npc.level,
            at: Vec3::new(x, y, z),
            wears: said("wears").map(|worn| worn.replace(' ', ",")),
            cast: said("cast"),
            taken: HALVED / (HALVED + stats.defense.max(0) as f32),
            aggro: traits.aggro_range.unwrap_or(15.0),
            arena: traits.leash_distance.unwrap_or(24.0),
            keeps: traits.wander_radius.unwrap_or(8.0),
            walk: spatial.walk_speed.unwrap_or(2.0),
            run: spatial.run_speed.unwrap_or(5.0),
            every: traits.attack_every.unwrap_or(2.5),
            enrage,
            moves,
            stages,
        })
    }

    /// Which stage it is in with `share` of its health left, from nought.
    pub fn stage(&self, share: f32) -> usize {
        self.stages.iter().filter(|at| share <= **at).count()
    }

    pub fn enraged(&self, share: f32) -> bool {
        share <= self.enrage.0
    }

    /// The next thing it does with `share` of its health left: one it has
    /// opened, by weight, and not its last again while it has another. `roll`
    /// is in `0..1`.
    pub fn choose(&self, share: f32, last: Option<usize>, roll: f32) -> Option<usize> {
        let open: Vec<usize> = (0..self.moves.len())
            .filter(|at| self.moves[*at].opens >= share && self.moves[*at].weight > 0.0)
            .collect();
        let fresh = |at: &usize| open.len() == 1 || Some(*at) != last;
        let all: f32 = open
            .iter()
            .filter(|at| fresh(at))
            .map(|at| self.moves[*at].weight)
            .sum();
        let mut left = roll * all;
        open.iter().copied().filter(fresh).find(|at| {
            left -= self.moves[*at].weight;
            left <= 0.0
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn h0lybyte() -> Fighter {
        Fighter::of("rentearth-h0lybyte")
            .expect("h0lybyte's row says where he is and how he fights")
    }

    #[test]
    fn his_row_gives_him_three_stages_and_more_to_do_in_each() {
        let him = h0lybyte();
        assert_eq!(him.stages.len(), 2, "{:?}", him.stages);
        assert_eq!([1.0, 0.5, 0.1].map(|share| him.stage(share)), [0, 1, 2]);
        assert!(him.enraged(0.1) && !him.enraged(0.5));
        for kind in [Kind::Burst, Kind::Field, Kind::Wave, Kind::Blink] {
            assert!(him.moves.iter().any(|m| m.kind == kind), "no {kind:?}");
        }
        assert!(him.taken < 1.0 && him.taken > 0.5);
        for m in &him.moves {
            assert!(
                m.kind == Kind::Blink || (m.amount > 0.0 && m.windup >= 0.6),
                "{m:?}"
            );
        }
    }

    #[test]
    fn no_one_strike_of_his_fells_a_player_whole() {
        let player = crate::actors::vitals::Vitals::adventurer().health.most;
        let him = h0lybyte();
        for m in &him.moves {
            assert!(m.amount * him.enrage.1 < player * 0.5, "{m:?}");
        }
    }

    #[test]
    fn he_does_only_what_he_has_opened_and_not_the_same_twice_running() {
        let him = h0lybyte();
        for n in 0..100 {
            let roll = n as f32 / 100.0;
            let at = him.choose(1.0, None, roll).unwrap();
            assert!(him.moves[at].opens >= 1.0);
            let next = him.choose(0.1, Some(at), roll).unwrap();
            assert_ne!(next, at);
        }
        let later: Vec<_> = (0..100)
            .filter_map(|n| him.choose(0.1, None, n as f32 / 100.0))
            .map(|at| him.moves[at].kind)
            .collect();
        assert!(later.contains(&Kind::Wave));
    }

    #[test]
    fn what_he_wears_is_his_rows() {
        use crate::items::gear::{Slot, Wears};
        let him = h0lybyte();
        let worn = Wears::parse(him.wears.as_deref().expect("his row dresses him"));
        let weapon = worn.0.get(&Slot::Weapon);
        assert!(weapon.is_some_and(|w| w.starts_with("sidearm")), "{worn:?}");
        assert!(!worn.0.contains_key(&Slot::Head), "{worn:?}");
    }

    #[test]
    fn one_who_is_no_boss_is_not_fought_as_one() {
        assert!(Fighter::of("rentearth-lucky").is_none());
        assert!(Fighter::of("cyber-brute").is_none());
    }
}
