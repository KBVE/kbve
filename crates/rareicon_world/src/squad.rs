//! A settlement's squads: five scouts each of the `docs/npcdb` row tagged
//! `squad`, as many squads as its barracks, keep and castle hold soldiers
//! for ([`crate::garrison`]), and one where nothing is built to hold them, so
//! a village is watched without a barracks. A city or a town keeps a squad
//! of magi besides, of the row tagged `magi`. Worked out the same on both
//! ends, as the villagers are.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use bevy_math::{IVec2, Vec2};
use kbve_proto::kbve::npc::v1::NpcRegistry;
use once_cell::race::OnceBox;
use prost::Message;

use crate::clock::WorldTime;
use crate::estate;
use crate::items::{self, Garb};
use crate::line::station;
use crate::settlement::{Lay, RowId, SettlementRow, registry, settlements};
use crate::sheet::NpcId;
use crate::structures::Storey;
#[cfg(test)]
use crate::villagers::square_of;
use crate::villagers::{Spot, middle, square_in};

/// Scouts in a squad.
pub const SCOUTS: usize = 5;

/// Squads a village or bigger keeps where nothing is built to hold soldiers.
pub const UNGARRISONED: usize = 1;

/// Squads of magi a city or a town keeps; a village keeps none.
pub const MAGI_SQUADS: usize = 1;

/// The number a town's first squad of magi goes by, past any its scouts or
/// its airborne squads could reach.
pub const MAGI: u8 = 100;

pub(crate) fn kind_of(settlement: &SettlementRow) -> Option<&'static str> {
    registry()
        .object_defs
        .iter()
        .find(|def| RowId::of(&def.r#ref) == settlement.id)
        .and_then(|def| def.sub_kind.as_deref())
}

/// How many squads `settlement` keeps: its garrisons' watch, or
/// [`UNGARRISONED`] for a city or a village with none. An outpost or a place
/// a game laid out for itself keeps none yet.
pub fn squads_in(settlement: &SettlementRow) -> usize {
    match kind_of(settlement) {
        Some("city" | "village") => crate::garrison::watch_in(settlement).max(UNGARRISONED),
        _ => 0,
    }
}

/// How many squads of magi `settlement` keeps, by its row's `sub_kind`.
pub fn magi_in(settlement: &SettlementRow) -> usize {
    match kind_of(settlement) {
        Some("city") => MAGI_SQUADS,
        _ => 0,
    }
}

/// One scout of one settlement's squad.
#[derive(Clone, Debug, PartialEq)]
pub struct Scout {
    /// The settlement it keeps watch over.
    pub town: RowId,
    /// Which of its town's squads it is in, from nought.
    pub squad: u8,
    /// Its place in the squad, from nought.
    pub nth: u8,
    /// Its row.
    pub npc: NpcId,
    /// Its row's name.
    pub name: &'static str,
    /// Where it stands watch.
    pub post: Spot,
    /// Where a fallen one's replacement comes out, trained: the door of the
    /// hall its calling trains at, or its post where its place has none.
    pub hall: Vec2,
    /// Its town's beat: the waypoints every squad of the town walks, in a
    /// loop round the town.
    pub beat: Arc<[Vec2]>,
    /// Of [`Self::beat`], what is walked by night: the waypoints on its
    /// town's side of every portcullis, which is let down after dark.
    pub night: Arc<[Vec2]>,
    /// Which share of [`Self::beat`] its squad walks, and how many shares
    /// its town's beat is cut into: a city's squads each keep a quarter.
    pub walks: (usize, usize),
}

/// Salts a squad's place in its beat's timing.
const LEG_SALT: i32 = 7193;

/// Legs of a beat walked in a day: half a minute of real time each, enough to
/// cross a town and stand a moment at the far end.
pub const LEGS_PER_DAY: f64 = 48.0;

impl Scout {
    /// Where it means to be at `now`: its place in its squad's file, behind
    /// the waypoint the squad has reached. On its post if its town has no beat.
    pub fn goal(&self, now: WorldTime) -> Spot {
        self.goal_behind(self.waypoint(now))
    }

    /// The waypoint its squad has reached at `now`, or `None` for a town with
    /// no beat. Cheap, where its place behind it is not: what a walker asking
    /// every tick keys its last place on.
    pub fn waypoint(&self, now: WorldTime) -> Option<Vec2> {
        let beat = match now.is_night() && !self.night.is_empty() {
            true => &self.night,
            false => &self.beat,
        };
        if beat.is_empty() {
            return None;
        }
        // Each squad on a beat of its own, so the realm's watch does not all
        // step off for its next corner in the same instant.
        let town = (self.town.0 ^ (self.town.0 >> 32)) as i32;
        let phase = f64::from(crate::noise::unit(crate::noise::hash(IVec2::new(
            town,
            i32::from(self.squad) + LEG_SALT,
        ))));
        let leg = (now.days() * LEGS_PER_DAY + phase).floor() as usize;
        // Its own quarter of the town's round, not the whole of it: every
        // squad walking the whole round met the others at its one bridge and
        // went over it in a file of thirty.
        let (share, shares) = self.walks;
        let shares = shares.max(1);
        let from = share * beat.len() / shares;
        let to = ((share + 1) * beat.len() / shares)
            .max(from + 1)
            .min(beat.len());
        Some(beat[from + leg % (to - from)])
    }

    /// Its place in its squad's file behind `waypoint`, or its post.
    pub fn goal_behind(&self, waypoint: Option<Vec2>) -> Spot {
        match waypoint {
            Some(waypoint) => Spot {
                at: station(waypoint, usize::from(self.nth)),
                storey: Storey::GROUND,
            },
            None => self.post,
        }
    }

    /// What it wears: what its row equips.
    pub fn kit(&self) -> Vec<Garb> {
        items::worn_by(self.npc)
    }
}

/// The first of this game's rows tagged `tag`, and its name.
fn tagged(tag: &str) -> Option<(NpcId, String)> {
    NpcRegistry::decode(kbve_registry::NPCDB)
        .expect("the baked creature registry decodes")
        .npcs
        .iter()
        .find(|npc| crate::sheet::ours(npc) && npc.tags.iter().any(|tagged| tagged == tag))
        .map(|npc| (NpcId::of(&npc.r#ref), npc.name.clone()))
}

/// The row a squad is raised from: the first tagged `squad`.
fn row() -> &'static Option<(NpcId, String)> {
    static ROW: OnceBox<Option<(NpcId, String)>> = OnceBox::new();
    ROW.get_or_init(|| Box::new(tagged("squad")))
}

/// The row a squad of magi is raised from: the first tagged `magi`.
fn magus() -> &'static Option<(NpcId, String)> {
    static ROW: OnceBox<Option<(NpcId, String)>> = OnceBox::new();
    ROW.get_or_init(|| Box::new(tagged("magi")))
}

/// The row squads are raised from, and its name.
pub fn raised_from() -> Option<(NpcId, &'static str)> {
    row().as_ref().map(|(npc, name)| (*npc, name.as_str()))
}

/// The row squads of magi are raised from, and its name.
pub fn magi_raised_from() -> Option<(NpcId, &'static str)> {
    magus().as_ref().map(|(npc, name)| (*npc, name.as_str()))
}

/// Every settlement's squads, in town then squad then place order, posted
/// round its square: evenly along the square's free tiles over the whole
/// town's watch, so no two scouts stand on one while the square has a tile
/// each. A settlement with no square has no squads yet.
pub fn squads() -> Vec<Scout> {
    // Laid out once for each estate: a town's beats and night beats are
    // routed over its ground, a tenth of a second and more each time, and
    // the server asks again whenever its watch is raised.
    static KEPT: std::sync::Mutex<Option<(estate::Stamp, Vec<Scout>)>> =
        std::sync::Mutex::new(None);
    ASKED.fetch_add(1, Ordering::Relaxed);
    let stamp = estate::stamp();
    if let Ok(kept) = KEPT.try_lock()
        && let Some((at, scouts)) = kept.as_ref()
        && *at == stamp
    {
        return scouts.clone();
    }
    LAID.fetch_add(1, Ordering::Relaxed);
    let scouts = laid_squads();
    if let Ok(mut kept) = KEPT.try_lock() {
        *kept = Some((stamp, scouts.clone()));
    }
    scouts
}

static ASKED: AtomicU64 = AtomicU64::new(0);
static LAID: AtomicU64 = AtomicU64::new(0);

/// How many times this process has asked for [`squads`], and how many of
/// those laid them out afresh rather than copying the kept ones.
pub fn asked() -> (u64, u64) {
    (ASKED.load(Ordering::Relaxed), LAID.load(Ordering::Relaxed))
}

/// [`squads`], laid out afresh.
fn laid_squads() -> Vec<Scout> {
    settlements()
        .iter()
        .flat_map(|settlement| {
            squads_of(
                settlement,
                estate::Town::Row(settlement.id),
                squads_in(settlement),
                magi_in(settlement),
            )
        })
        .collect()
}

/// How many squads a place [`crate::settle_gen`] laid out keeps: its
/// garrisons' watch, or [`UNGARRISONED`] for a village or bigger with none; a
/// hamlet none, as a settlement row with no kind keeps none.
pub fn squads_for(place: &crate::generated::Place) -> usize {
    match place.tier {
        crate::settle_gen::Tier::Hamlet => 0,
        _ => crate::garrison::watch_in(&place.row).max(UNGARRISONED),
    }
}

/// A generated place's squads, by the rule a settlement row's are raised:
/// a function of its region, the same wherever it is asked.
pub fn squads_of_place(place: &crate::generated::Place) -> Vec<Scout> {
    squads_of(
        &place.row,
        estate::Town::Region(place.region),
        squads_for(place),
        magi_for(place.tier),
    )
}

/// How many squads of magi a place [`crate::settle_gen`] laid out keeps: a
/// town or a city one.
pub fn magi_for(tier: crate::settle_gen::Tier) -> usize {
    use crate::settle_gen::Tier;
    match tier {
        Tier::Hamlet | Tier::Village => 0,
        Tier::Town | Tier::City => MAGI_SQUADS,
    }
}

/// `squads` squads of scouts and `magi` of magi of `settlement`, laid out as
/// `town`. The scouts are posted round its square: evenly along the square's
/// free tiles, so no two stand on one while the square has a tile each. The
/// magi muster at the door of the building their calling trains at, and a
/// settlement with none raises none. A settlement with no square has no
/// squads.
pub fn squads_of(
    settlement: &SettlementRow,
    town: estate::Town,
    squads: usize,
    magi: usize,
) -> Vec<Scout> {
    let Some((npc, name)) = row().as_ref() else {
        return Vec::new();
    };
    let trained = magus()
        .as_ref()
        .filter(|_| magi > 0)
        .and_then(|magus| Some((magus, trained_at(settlement, magus.0)?)));
    let magi = trained.map_or(0, |_| magi);
    let square = square_in(settlement, town);
    let scouts = squads * SCOUTS;
    let barracks = trained_at(settlement, *npc);
    if scouts + magi == 0 {
        return Vec::new();
    }
    let beat = beat_in(settlement, town);
    let night = night_beat(settlement, &beat);
    let walked = squads + magi;
    let watch = (0..scouts).filter_map(|at| {
        let tile = *square.get(at * square.len() / scouts)?;
        Some(Scout {
            town: settlement.id,
            squad: (at / SCOUTS) as u8,
            nth: (at % SCOUTS) as u8,
            npc: *npc,
            name,
            post: Spot {
                at: middle(tile),
                storey: Storey::GROUND,
            },
            hall: barracks.unwrap_or(middle(tile)),
            walks: (at / SCOUTS, walked),
            beat: beat.clone(),
            night: night.clone(),
        })
    });
    let magi = trained.into_iter().flat_map(|((npc, name), door)| {
        let beat = beat.clone();
        let night = night.clone();
        (0..magi * SCOUTS).map(move |at| Scout {
            town: settlement.id,
            squad: MAGI + (at / SCOUTS) as u8,
            nth: (at % SCOUTS) as u8,
            npc: *npc,
            name,
            post: Spot {
                at: station(door, at % SCOUTS),
                storey: Storey::GROUND,
            },
            hall: door,
            walks: (squads + at / SCOUTS, walked),
            beat: beat.clone(),
            night: night.clone(),
        })
    });
    watch.chain(magi).collect()
}

/// How far out of its door a building's trainees muster, in tiles.
const MUSTERS_OUT: i32 = 2;

/// Where the trainees of row `npc` muster in `settlement`: a couple of tiles
/// out of the door of its first lot built as the first of the halls `npc`'s
/// calling trains at that it has, in the order the calling lists them: a
/// scout's barracks before an inn. `None` where it has none.
pub fn trained_at(settlement: &SettlementRow, npc: NpcId) -> Option<Vec2> {
    npc.calling()?.trains_at.iter().find_map(|hall| {
        settlement.lots.iter().find_map(|lot| {
            let row = crate::settlement::find(lot.building)?;
            if row.slug != *hall {
                return None;
            }
            let plan = estate::plan_of(row, lot.facing, estate::Style::ROW).ok()?;
            let door = plan.entrance()?;
            Some(middle(
                lot.corner + door.tile + door.side.out() * MUSTERS_OUT,
            ))
        })
    })
}

/// A town's beat: the middle of each of its squares, streets and lanes, in
/// turn round the town's middle, so walking it in order is a loop rather than
/// a zigzag. Alleys and gardens are nobody's beat.
pub fn beat_of(settlement: &SettlementRow) -> Arc<[Vec2]> {
    beat_in(settlement, estate::Town::Row(settlement.id))
}

/// [`beat_of`] for `settlement` laid out as `town`.
pub fn beat_in(settlement: &SettlementRow, town: estate::Town) -> Arc<[Vec2]> {
    let middle_of_town = (settlement.origin.as_vec2() + settlement.extent.as_vec2() / 2.0)
        * crate::chunk::TILE_SIZE as f32;
    let mut waypoints: Vec<Vec2> = estate::current()
        .grounds_in(settlement, town)
        .iter()
        .filter(|ground| {
            matches!(
                ground.kind,
                Lay::Paving | Lay::Street | Lay::Lane | Lay::Quay
            )
        })
        .map(|ground| middle(ground.low + ground.size / IVec2::splat(2)))
        .collect();
    waypoints.sort_by(|one, other| {
        let angle = |at: &Vec2| (*at - middle_of_town).to_angle();
        angle(one).total_cmp(&angle(other))
    });
    waypoints.dedup();
    waypoints.into()
}

/// Tiles round a town a night's beat is looked for in, past its own ground.
const NIGHT_MARGIN: i32 = 8;

/// Of `beat`, the waypoints walked to from the one nearest the town's middle
/// without passing under any of its portcullises: the beat of a night, when
/// they are let down. The whole beat for a town with none.
fn night_beat(settlement: &SettlementRow, beat: &Arc<[Vec2]>) -> Arc<[Vec2]> {
    use crate::great_doors::{Kind, doors};
    let gates: Vec<(IVec2, IVec2)> = doors()
        .iter()
        .filter(|door| door.town == settlement.id && matches!(door.kind, Kind::Portcullis { .. }))
        .map(|door| (door.low, door.low + door.size))
        .collect();
    if gates.is_empty() {
        return beat.clone();
    }
    let margin = IVec2::splat(NIGHT_MARGIN);
    let low = settlement.origin - margin;
    let size = settlement.extent + margin * 2;
    let slot = |tile: IVec2| {
        let at = tile - low;
        (at.cmpge(IVec2::ZERO).all() && at.cmplt(size).all())
            .then(|| (at.y * size.x + at.x) as usize)
    };
    let gated = |tile: IVec2| {
        gates
            .iter()
            .any(|(a, b)| tile.cmpge(*a).all() && tile.cmplt(*b).all())
    };
    let middle_of_town = (settlement.origin.as_vec2() + settlement.extent.as_vec2() / 2.0)
        * crate::chunk::TILE_SIZE as f32;
    let Some(from) = beat
        .iter()
        .min_by(|a, b| {
            a.distance_squared(middle_of_town)
                .total_cmp(&b.distance_squared(middle_of_town))
        })
        .map(|at| crate::chunk::world_to_tile(*at))
    else {
        return beat.clone();
    };
    let mut seen = vec![false; (size.x * size.y) as usize];
    let mut frontier = std::collections::VecDeque::new();
    if let Some(at) = slot(from) {
        seen[at] = true;
        frontier.push_back(from);
    }
    while let Some(here) = frontier.pop_front() {
        for way in [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y] {
            let next = here + way;
            let Some(at) = slot(next) else {
                continue;
            };
            if seen[at]
                || gated(next)
                || !crate::route::passable(here, way, crate::route::Walker::Folk)
            {
                continue;
            }
            seen[at] = true;
            frontier.push_back(next);
        }
    }
    let kept: Vec<Vec2> = beat
        .iter()
        .copied()
        .filter(|waypoint| slot(crate::chunk::world_to_tile(*waypoint)).is_some_and(|at| seen[at]))
        .collect();
    kept.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::{LEATHER, Slot};

    /// By night Rareford's squads keep inside its gates, which are let down
    /// after dark: Eastgate and the ward beyond them are walked by day only.
    #[test]
    fn a_squad_keeps_inside_its_gates_by_night() {
        let rareford = RowId::of("rareford");
        let scouts: Vec<Scout> = squads()
            .into_iter()
            .filter(|scout| scout.town == rareford)
            .collect();
        let scout = scouts.first().expect("Rareford keeps squads");
        let row = settlements().iter().find(|row| row.id == rareford).unwrap();
        let eastgate = scout
            .beat
            .iter()
            .copied()
            .find(|at| {
                let local = crate::chunk::world_to_tile(*at) - row.origin;
                local.x > 174
            })
            .expect("Eastgate is on Rareford's beat");
        assert!(!scout.night.is_empty());
        assert!(scout.night.len() < scout.beat.len());
        assert!(!scout.night.contains(&eastgate), "Eastgate walked by night");
        let night = WorldTime::from_days(3.0);
        assert!(night.is_night());
        for scout in &scouts {
            for hour in 0..12 {
                let now = WorldTime::from_days(3.0 + f64::from(hour) / 200.0);
                let goal = scout.goal(now).at;
                let walked = scout
                    .night
                    .iter()
                    .any(|at| (0..SCOUTS).any(|nth| station(*at, nth).distance(goal) < 1.0));
                assert!(
                    walked || goal == scout.post.at,
                    "{goal} is off the night's beat"
                );
            }
        }
    }

    /// No scout's place on its beat is on a bridge's deck: one stood there
    /// would be stood on a drawbridge, which rises at night.
    #[test]
    fn no_scout_stands_its_beat_on_a_bridge() {
        for scout in squads() {
            for waypoint in scout.beat.iter() {
                let goal = station(*waypoint, usize::from(scout.nth));
                assert!(
                    !crate::bridge::on_deck(goal),
                    "{:?}'s scout {} stands at {goal}, on a deck",
                    scout.town,
                    scout.nth
                );
            }
        }
    }

    /// A city's squads walk shares of its round apart, not the whole of it
    /// each: over a day's light no two squads stand at one waypoint, so they never
    /// all come over one bridge in a file.
    #[test]
    fn a_citys_squads_walk_shares_of_its_round_apart() {
        let rareford = RowId::of("rareford");
        let mut walked: std::collections::HashMap<u8, std::collections::HashSet<(i32, i32)>> =
            std::collections::HashMap::new();
        for scout in squads()
            .into_iter()
            .filter(|scout| scout.town == rareford && scout.nth == 0)
        {
            // By day, when the whole round is walked.
            for leg in 0..LEGS_PER_DAY as u32 / 2 {
                let now = WorldTime::from_days(3.3 + f64::from(leg) / LEGS_PER_DAY + 0.001);
                let at = scout.goal(now).at.round().as_ivec2();
                walked.entry(scout.squad).or_default().insert((at.x, at.y));
            }
        }
        assert!(walked.len() > 1, "Rareford keeps one squad");
        let squads: Vec<_> = walked.values().collect();
        for (k, one) in squads.iter().enumerate() {
            for other in &squads[k + 1..] {
                assert!(one.is_disjoint(other), "two squads walk one waypoint");
            }
        }
    }

    #[test]
    fn a_scout_is_a_goblin_in_leather() {
        let npc = NpcId::of("goblin-scout");
        assert_eq!(row().as_ref().map(|(id, _)| *id), Some(npc));
        assert_eq!(npc.kin(), Some("goblin"));
        let kit = items::worn_by(npc);
        for slot in [Slot::Gloves, Slot::Shoes, Slot::Shoulders, Slot::Belt] {
            let garb = kit
                .iter()
                .find(|garb| garb.slot == slot)
                .unwrap_or_else(|| panic!("a scout has no {slot:?}"));
            assert!(garb.hue >= LEATHER, "a scout's {slot:?} is not leather");
        }
        for slot in [Slot::Shirt, Slot::Bottoms, Slot::Sword] {
            assert!(
                kit.iter().any(|garb| garb.slot == slot),
                "a scout has no {slot:?}"
            );
        }
        assert_eq!(
            kit.len(),
            npc.equipped().len(),
            "a scout wears something its row does not equip, or is missing an item"
        );
    }

    /// Rareford's keep and barracks hold the soldiers for five squads on the
    /// watch; Long Field, with nothing built to hold them, keeps one.
    #[test]
    fn a_town_keeps_the_squads_its_garrisons_hold() {
        let all = squads();
        let kept = |slug: &str| {
            let town = RowId::of(slug);
            let watch: Vec<&Scout> = all.iter().filter(|scout| scout.town == town).collect();
            for squad in 0..squads_in(settlements().iter().find(|row| row.id == town).unwrap()) {
                let members = watch
                    .iter()
                    .filter(|scout| usize::from(scout.squad) == squad);
                assert_eq!(
                    members.count(),
                    SCOUTS,
                    "{slug}'s squad {squad} is not five"
                );
            }
            watch.iter().filter(|scout| scout.squad < MAGI).count() / SCOUTS
        };
        assert_eq!(kept("rareford"), 5);
        assert_eq!(kept("long-field-village"), UNGARRISONED);
    }

    /// A city keeps a squad of magi besides its scouts, every one of them a
    /// goblin mage in the chapel's linen, numbered past any scout; a village
    /// keeps none.
    #[test]
    fn a_city_keeps_a_squad_of_magi() {
        let mage = NpcId::of("goblin-mage");
        assert_eq!(magi_raised_from().map(|(npc, _)| npc), Some(mage));
        let all = squads();
        let magi = |slug: &str| {
            let town = RowId::of(slug);
            all.iter()
                .filter(|scout| scout.town == town && scout.squad >= MAGI)
                .collect::<Vec<_>>()
        };
        let rareford = magi("rareford");
        assert_eq!(rareford.len(), MAGI_SQUADS * SCOUTS);
        for magus in &rareford {
            assert_eq!(magus.npc, mage);
            assert_eq!(magus.name, "Goblin Mage");
        }
        assert!(
            all.iter()
                .filter(|scout| scout.squad < MAGI)
                .all(|scout| scout.npc != mage),
            "a mage was put among the scouts"
        );
        assert!(magi("long-field-village").is_empty());
        let row = settlements()
            .iter()
            .find(|row| row.id == RowId::of("rareford"))
            .unwrap();
        let door = trained_at(row, mage).expect("Rareford has no wizard tower");
        let tile = crate::chunk::TILE_SIZE as f32;
        for magus in &rareford {
            assert!(
                magus.post.at.distance(door) <= 3.0 * tile,
                "a mage posted {} from the tower door",
                magus.post.at.distance(door) / tile
            );
        }
        let kit = rareford[0].kit();
        let hat = kit
            .iter()
            .find(|garb| garb.slot == Slot::Hat)
            .expect("a mage has no hat");
        assert_eq!(hat.pick, 12, "not the witch hat");
        assert!(kit.iter().any(|garb| garb.casts().is_some()), "no wand");
    }

    /// Rareford's scouts are replaced out of its barracks -- not its inns,
    /// which their calling lists after -- and its magi out of its tower.
    #[test]
    fn a_fallen_one_comes_back_from_its_hall() {
        let row = settlements()
            .iter()
            .find(|row| row.id == RowId::of("rareford"))
            .unwrap();
        let tile = crate::chunk::TILE_SIZE as f32;
        let lot = |id: &str| {
            let lot = row.lots.iter().find(|lot| lot.id == id).unwrap();
            lot.corner.as_vec2() * tile
        };
        let watch: Vec<Scout> = squads()
            .into_iter()
            .filter(|scout| scout.town == row.id)
            .collect();
        let scout = watch.iter().find(|scout| scout.squad < MAGI).unwrap();
        let magus = watch.iter().find(|scout| scout.squad >= MAGI).unwrap();
        assert!(
            scout.hall.distance(lot("barracks")) < 16.0 * tile,
            "a scout comes back {} tiles from the barracks",
            scout.hall.distance(lot("barracks")) / tile
        );
        assert_eq!(Some(magus.hall), trained_at(row, magus.npc));
        assert!(magus.hall.distance(lot("wizard_tower")) < 16.0 * tile);
    }

    /// A place with no wizard tower raises no magi, however many it is asked
    /// for; its scouts are raised as ever.
    #[test]
    fn no_tower_no_magi() {
        let row = settlements()
            .iter()
            .find(|row| row.id == RowId::of("long-field-village"))
            .unwrap();
        assert_eq!(trained_at(row, NpcId::of("goblin-mage")), None);
        let watch = squads_of(row, estate::Town::Row(row.id), UNGARRISONED, MAGI_SQUADS);
        assert!(
            watch.iter().all(|scout| scout.squad < MAGI),
            "magi with no tower"
        );
        assert_eq!(watch.len(), UNGARRISONED * SCOUTS);
    }

    #[test]
    fn no_two_scouts_of_a_town_share_a_post() {
        let all = squads();
        for settlement in settlements() {
            let watch: Vec<&Scout> = all
                .iter()
                .filter(|scout| scout.town == settlement.id)
                .collect();
            if square_of(settlement).len() < watch.len() {
                continue;
            }
            for (at, one) in watch.iter().enumerate() {
                for other in &watch[at + 1..] {
                    assert_ne!(
                        one.post, other.post,
                        "two of {}'s scouts share a post",
                        settlement.slug
                    );
                }
            }
        }
    }

    #[test]
    fn a_squad_walks_its_beat_in_file() {
        let all = squads();
        let squad: Vec<&Scout> = all
            .iter()
            .filter(|scout| scout.town == RowId::of("rareford") && scout.squad == 0)
            .collect();
        assert!(squad[0].beat.len() > 1, "rareford has no beat to walk");
        let village = all
            .iter()
            .find(|scout| scout.town == RowId::of("long-field-village"))
            .expect("long field keeps a squad");
        assert!(village.beat.len() > 1, "long field has no beat to walk");
        let morning = WorldTime::from_days(3.25);
        let later = WorldTime::from_days(3.25 + 1.0 / LEGS_PER_DAY);
        assert_ne!(
            squad[0].goal(morning),
            squad[0].goal(later),
            "the squad stood still"
        );
        let leader = squad[0].goal(morning).at;
        for scout in &squad[1..] {
            let at = scout.goal(morning).at;
            assert_eq!(at, crate::line::station(leader, usize::from(scout.nth)));
            assert!(!crate::route::blocked(leader, at, &crate::route::Unknown));
        }
    }

    #[test]
    fn a_citys_squads_walk_different_quarters() {
        let all = squads();
        let now = WorldTime::from_days(3.5);
        let mut leading: Vec<Vec2> = all
            .iter()
            .filter(|scout| scout.town == RowId::of("rareford") && scout.nth == 0)
            .map(|scout| scout.goal(now).at)
            .collect();
        let squads = leading.len();
        leading.sort_by(|one, other| one.x.total_cmp(&other.x).then(one.y.total_cmp(&other.y)));
        leading.dedup();
        assert_eq!(
            leading.len(),
            squads,
            "two of rareford's squads walk as one"
        );
    }

    /// A city's squads do not all step off for their next corner at once.
    #[test]
    fn a_citys_squads_step_off_at_their_own_moments() {
        let leaders: Vec<Scout> = squads()
            .into_iter()
            .filter(|scout| scout.town == RowId::of("rareford") && scout.nth == 0)
            .collect();
        assert!(leaders.len() > 1);
        let leg = 1.0 / LEGS_PER_DAY;
        let steps = 200;
        let set_off: Vec<usize> = leaders
            .iter()
            .map(|leader| {
                let at = |n: usize| {
                    leader.goal(WorldTime::from_days(3.0 + leg * n as f64 / steps as f64))
                };
                (1..=steps)
                    .find(|n| at(*n) != at(n - 1))
                    .expect("a squad that never moved on")
            })
            .collect();
        let mut moments = set_off.clone();
        moments.sort_unstable();
        moments.dedup();
        assert!(
            moments.len() > 1,
            "every squad stepped off at once: {set_off:?}"
        );
    }

    /// A beat laid out on a tick before any road is, and so kept with none, is the whole one: the
    /// roads near a town with a portcullis open no way to a waypoint. A row this fails for needs
    /// `squads` to keep nothing that went without. In a process of its own, as other tests lay roads.
    #[test]
    fn a_beat_laid_out_before_the_roads_is_the_whole_one() {
        const ALONE: &str = "RAREICON_BEATS_ALONE";
        const NAME: &str = "squad::tests::a_beat_laid_out_before_the_roads_is_the_whole_one";
        if std::env::var_os(ALONE).is_none() {
            let ran = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", NAME, "--nocapture"])
                .env(ALONE, "1")
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&ran.stdout);
            assert!(
                ran.status.success() && said.contains("1 passed"),
                "{said}{}",
                String::from_utf8_lossy(&ran.stderr)
            );
            return;
        }
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(|| {
                use crate::memo::noting;
                use crate::settle::network::{as_a_frame, building};
                let (early, without) = noting(|| as_a_frame(squads));
                assert!(without, "no road was missing: nothing is shown");
                building(laid_squads);
                // Or it is handed the bridge patches the tick kept in part.
                crate::memo::made_more();
                let (whole, without) = noting(|| building(laid_squads));
                assert!(!without, "the whole beats went without a road");
                assert!(whole.iter().any(|scout| scout.night != scout.beat));
                assert!(early == whole, "a beat kept early is not the whole one");
            })
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    fn the_squads_are_the_same_every_time() {
        assert_eq!(squads(), squads());
    }
}

#[cfg(test)]
mod generated_places {
    use super::*;
    use crate::settle_gen::Tier;

    /// The first generated place near the middle of the world built to at
    /// least `tier`.
    fn a_place(tier: Tier) -> std::sync::Arc<crate::generated::Place> {
        (-12..=12)
            .flat_map(|y| (-12..=12).map(move |x| IVec2::new(x, y)))
            .filter_map(crate::generated::place)
            .find(|place| place.tier as u8 >= tier as u8)
            .expect("no generated place that big near the middle of the world")
    }

    /// A generated village or bigger keeps its watch and is lived in, the same
    /// people on its square and in its houses every time it is laid out.
    #[test]
    fn a_generated_place_is_watched_and_lived_in() {
        let place = a_place(Tier::Village);
        let watch = squads_of_place(&place);
        let squads = squads_for(&place);
        assert_eq!(
            watch
                .iter()
                .filter(|scout| usize::from(scout.squad) < squads)
                .count(),
            squads * SCOUTS,
            "{:?}",
            place.tier
        );
        assert!(watch.len() <= (squads + magi_for(place.tier)) * SCOUTS);
        assert!(watch.iter().all(|scout| scout.town == place.row.id));
        let people = crate::villagers::residents_of(&place);
        assert!(
            !people.is_empty(),
            "nobody lives in a generated {:?}",
            place.tier
        );
        assert_eq!(watch, squads_of_place(&place));
        let again = crate::villagers::residents_of(&place);
        assert_eq!(
            people
                .iter()
                .map(|one| (one.npc, one.home))
                .collect::<Vec<_>>(),
            again
                .iter()
                .map(|one| (one.npc, one.home))
                .collect::<Vec<_>>()
        );
    }
}
