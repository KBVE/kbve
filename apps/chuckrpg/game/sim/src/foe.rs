//! Those who fight in the dungeon. Its walls are known to pages alone, so the
//! page of a player near one moves it; how hurt it is, that it is dead and what
//! was taken from it are the zone's to say.

use std::collections::BTreeMap;

use bevy_ecs::prelude::*;

use crate::creature;
use crate::dungeon::{Block, FADES, Place};
use crate::raid;
use crate::rows::BONE_TRICERATOPS_HP as BEAST_HP;
use crate::zone::{PlayerId, TICK_HZ};

/// The most there are at once, the most one page moves, and how long an id is.
pub const MOST: usize = 2048;
pub const LEADS: usize = 16;
const LONG: usize = 48;
/// How far from a foe one may be to move it, and to strike it, metres.
pub(crate) const REACH: f32 = 50.0;
/// How near someone must be for it to be told of, in the dungeon and in the
/// open, metres.
const SHOWS: [f32; 2] = [45.0, 90.0];
/// Ticks without a word of one before anyone else may move it.
pub(crate) const SILENT: u64 = TICK_HZ as u64;
/// What one blow takes off a limb at most.
const HARM: f32 = 6.0;

pub const LIMBS: usize = 15;
/// What each limb has when whole, in the order of `PLANS` in src/limbs.ts.
pub const WHOLE: [f32; LIMBS] = [
    3.0, 5.0, 5.0, 3.0, 3.0, 2.0, 2.0, 1.0, 1.0, 4.0, 4.0, 3.0, 3.0, 2.0, 2.0,
];
/// The first cut of each and how many it has, by `CUTS` in src/sever.ts.
const CUTS: [(u32, u32); LIMBS] = [
    (0, 1),
    (0, 0),
    (0, 0),
    (1, 3),
    (15, 3),
    (4, 3),
    (18, 3),
    (7, 1),
    (21, 1),
    (8, 3),
    (22, 3),
    (11, 3),
    (25, 3),
    (14, 1),
    (28, 1),
];
/// Those it cannot stand without, and the cuts that fell it.
const STANDS: [usize; 7] = [0, 1, 2, 9, 10, 11, 12];
const FELLS: u32 = 1 | 0x7f << 8 | 0x7f << 22;
const ALL: u32 = (1 << 29) - 1;

/// The old bones in a great hall. Its health is one, kept as that of the first
/// limb; its cuts are by `SEAMS` in src/beast.ts, of which some come off while
/// it stands. One that is up is told of with a pitch of 1. Once it is dead the
/// next three limbs have x and z of where it fell, and its yaw.
const BEAST: &str = "bone-triceratops";
const BEAST_CUTS: u32 = (1 << 12) - 1;
const BEAST_LOOSE: u32 = 0b1111_1110;
/// What one blow takes of it at most.
const BEAST_HARM: f32 = 30.0;

/// How the id of a necromancer ends, as in src/rival.ts, and how much of what
/// it has whole it may drain at once. What ends in `RISES` was raised from the
/// dead foe whose id is the rest of it.
const RIVAL: &str = ",necromancer";
const DRAINS: f32 = 0.4;
const RISES: char = '^';

#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub id: String,
    pub kind: String,
}

#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Stood {
    pub foot: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub below: bool,
}

impl Stood {
    pub(crate) fn sound(&self) -> bool {
        let all = self.foot.iter().chain([&self.yaw, &self.pitch]);
        all.copied().all(f32::is_finite)
    }

    /// Whether one at `foot` is told of it.
    pub(crate) fn shows(&self, foot: [f32; 3], below: bool) -> bool {
        self.far(foot, below) <= SHOWS[usize::from(!self.below)]
    }

    pub(crate) fn far(&self, foot: [f32; 3], below: bool) -> f32 {
        if self.below == below {
            (self.foot[0] - foot[0]).hypot(self.foot[2] - foot[2])
        } else {
            f32::INFINITY
        }
    }
}

/// How hurt it is, limb by limb, and which cuts it has lost what is past.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Limbs {
    pub health: [f32; LIMBS],
    pub gone: u32,
}

#[derive(Component)]
pub struct Dead;

/// Whose page moves it, and when that was last heard from.
#[derive(Component, Clone, Copy, Debug)]
pub struct Led {
    pub by: PlayerId,
    heard: u64,
}

/// How many of each thing were taken from it since it fell.
#[derive(Component, Clone, Debug, Default)]
pub struct Taken(BTreeMap<String, u32>);

#[derive(Component)]
pub struct Near(u64);

/// All there are, by id, and those whose fate has changed since it was last told.
#[derive(Resource, Default)]
pub struct Foes {
    all: BTreeMap<String, Entity>,
    pub(crate) changed: Vec<String>,
    pub(crate) now: u64,
    /// What was taken of those who are not here, by all the zone knows.
    absent: BTreeMap<String, BTreeMap<String, u32>>,
}

/// One as a page has moved it.
#[derive(Clone, Debug, PartialEq)]
pub struct FoeState {
    pub id: String,
    pub kind: String,
    pub led_by: Option<PlayerId>,
    pub at: Stood,
}

/// What has become of one; `None` for one that is as it was laid out again.
#[derive(Clone, Debug, PartialEq)]
pub struct Fate {
    pub id: String,
    pub was: Option<Became>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Became {
    pub limbs: Limbs,
    pub dead: bool,
    pub taken: Vec<(String, u32)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Blow {
    pub foe: String,
    pub limb: usize,
    pub harm: f32,
    /// All it has lost once this has landed.
    pub gone: u32,
}

fn named(id: &str) -> bool {
    !id.is_empty() && id.len() <= LONG && id.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
}

impl Limbs {
    fn whole() -> Self {
        Self {
            health: WHOLE,
            gone: 0,
        }
    }

    fn of(kind: &str) -> Self {
        if kind != BEAST {
            return Self::whole();
        }
        let mut health = [0.0; LIMBS];
        health[0] = BEAST_HP;
        Self { health, gone: 0 }
    }

    /// Takes a blow on a beast.
    fn gores(&mut self, blow: &Blow) {
        self.health[0] = (self.health[0] - blow.harm.min(BEAST_HARM)).max(0.0);
        let may = if self.health[0] > 0.0 {
            BEAST_LOOSE
        } else {
            BEAST_CUTS
        };
        self.gone |= blow.gone & may;
    }

    /// Takes a blow. What it is said to cut off comes off only if it ruined
    /// the limb.
    fn take(&mut self, blow: &Blow) {
        let health = &mut self.health[blow.limb];
        *health = (*health - blow.harm.min(HARM)).max(0.0);
        let lost = blow.gone & ALL & !self.gone;
        if lost == 0 || *health > 0.01 || CUTS[blow.limb].1 == 0 {
            return;
        }
        self.lose(lost);
    }

    fn lose(&mut self, lost: u32) {
        self.gone |= lost;
        for (limb, (first, many)) in CUTS.into_iter().enumerate() {
            let own = ((1 << many) - 1) << first;
            if lost & own != 0 {
                // A stump can be cut again, as easily as a hand.
                let left = self.gone & (1 << first) == 0;
                self.health[limb] = f32::from(u8::from(left));
            }
        }
    }

    /// Has `much` of what each limb has when whole come back to it, but for what
    /// is cut off.
    fn mend(&mut self, much: f32) {
        for (limb, (first, many)) in CUTS.into_iter().enumerate() {
            let own = ((1 << many) - 1) << first;
            let most = if self.gone & own == 0 {
                WHOLE[limb]
            } else if self.gone & (1 << first) == 0 {
                1.0
            } else {
                continue;
            };
            self.health[limb] = (self.health[limb] + most * much).min(most);
        }
    }

    fn falls(&self) -> bool {
        self.gone & FELLS != 0 || STANDS.iter().any(|&l| self.health[l] <= 0.0)
    }
}

/// Has one more there, if there is room.
pub(crate) fn lay(world: &mut World, name: Named, at: Stood, tick: u64) -> Option<Entity> {
    let all = &world.resource::<Foes>().all;
    if all.len() >= MOST || all.contains_key(&name.id) {
        return None;
    }
    let id = name.id.clone();
    let taken = world.resource_mut::<Foes>().absent.remove(&id);
    let entity = world
        .spawn((
            Limbs::of(&name.kind),
            name,
            at,
            Taken(taken.unwrap_or_default()),
            Near(tick),
        ))
        .id();
    let mut foes = world.resource_mut::<Foes>();
    foes.all.insert(id.clone(), entity);
    foes.changed.push(id);
    Some(entity)
}

/// Has one gone for good.
pub(crate) fn lose(world: &mut World, entity: Entity) {
    let Some(name) = world.entity_mut(entity).take::<Named>() else {
        return;
    };
    world.despawn(entity);
    let mut foes = world.resource_mut::<Foes>();
    foes.all.remove(&name.id);
    foes.changed.push(name.id);
}

/// Takes in where a player has the foes their page moves; what they no longer
/// speak of is anyone's. Gives those it was theirs to move.
pub fn lead(
    world: &mut World,
    (by, foot, below): (PlayerId, [f32; 3], bool),
    told: Vec<(Named, Stood)>,
    tick: u64,
) -> Vec<String> {
    let mut theirs = Vec::new();
    for (name, at) in told.into_iter().take(LEADS) {
        if !named(&name.id)
            || creature::wolf(&name.id).is_some()
            || !at.sound()
            || at.far(foot, below) > REACH
        {
            continue;
        }
        let led = Led { by, heard: tick };
        let id = name.id.clone();
        match world.resource::<Foes>().all.get(&id).copied() {
            Some(entity) => {
                let mut foe = world.entity_mut(entity);
                let free = foe.get::<Led>().is_none_or(|l| l.by == by);
                if !free || foe.contains::<Dead>() {
                    continue;
                }
                let rests = foe.contains::<Led>()
                    && foe.get::<Named>().is_some_and(|n| n.kind == BEAST)
                    && foe.get::<Stood>().is_some_and(|s| s.pitch > 0.5)
                    && at.pitch <= 0.5;
                foe.insert((led, at));
                // Lying down is its only rest; what came off stays off.
                if rests {
                    foe.get_mut::<Limbs>().unwrap().health[0] = BEAST_HP;
                    world.resource_mut::<Foes>().changed.push(id.clone());
                }
            }
            // Raiders are the zone's own: one that is gone stays so.
            None if raid::is(&id) => continue,
            None => {
                let was = match id.strip_suffix(RISES).map(|dead| body(world, dead)) {
                    Some(None) => continue,
                    was => was.flatten(),
                };
                let Some(entity) = lay(world, name, at, tick) else {
                    continue;
                };
                let mut foe = world.entity_mut(entity);
                foe.insert(led);
                if let Some((gone, taken)) = was {
                    foe.get_mut::<Limbs>().unwrap().lose(gone);
                    foe.insert(taken);
                }
            }
        }
        theirs.push(id);
    }
    let left: Vec<Entity> = world
        .query::<(Entity, &Named, &Led)>()
        .iter(world)
        .filter(|(_, n, l)| l.by == by && !theirs.contains(&n.id))
        .map(|(e, ..)| e)
        .collect();
    for entity in left {
        world.entity_mut(entity).remove::<Led>();
    }
    theirs
}

/// What a dead foe has lost, and what was taken from it.
fn body(world: &World, id: &str) -> Option<(u32, Taken)> {
    let entity = *world.resource::<Foes>().all.get(id)?;
    world.get::<Dead>(entity)?;
    let gone = world.get::<Limbs>(entity)?.gone;
    Some((gone, world.get::<Taken>(entity)?.clone()))
}

fn find(world: &World, id: &str, foot: [f32; 3], below: bool) -> Option<Entity> {
    let entity = *world.resource::<Foes>().all.get(id)?;
    let near = world.get::<Stood>(entity)?.far(foot, below) <= REACH;
    near.then_some(entity)
}

/// A player's blow. Returns whether there was anyone for it to land on.
pub fn strike(world: &mut World, foot: [f32; 3], below: bool, blow: &Blow) -> bool {
    let mends = blow.harm < 0.0 && blow.foe.ends_with(RIVAL);
    if blow.limb >= LIMBS || !blow.harm.is_finite() || (blow.harm < 0.0 && !mends) {
        return false;
    }
    let Some(entity) = find(world, &blow.foe, foot, below) else {
        return false;
    };
    let mut foe = world.entity_mut(entity);
    let mut limbs = *foe.get::<Limbs>().unwrap();
    let was = limbs;
    if mends && foe.contains::<Dead>() {
        return false;
    }
    let beast = foe.get::<Named>().is_some_and(|n| n.kind == BEAST);
    if mends {
        limbs.mend((-blow.harm).min(DRAINS));
    } else if beast {
        limbs.gores(blow);
    } else {
        limbs.take(blow);
    }
    if limbs != was {
        foe.insert(limbs);
        let falls = if beast {
            limbs.health[0] <= 0.0
        } else {
            limbs.falls()
        };
        if falls && !foe.contains::<Dead>() {
            if beast {
                let at = *foe.get::<Stood>().unwrap();
                limbs.health[1..4].copy_from_slice(&[at.foot[0], at.foot[2], at.yaw]);
                foe.insert(limbs);
            }
            foe.insert(Dead).remove::<Led>();
        }
        world.resource_mut::<Foes>().changed.push(blow.foe.clone());
    }
    true
}

/// Someone takes `count` of a thing from a dead foe, of which `had` were taken
/// before as they know it. Returns whether they were the first to.
pub fn search(
    world: &mut World,
    (foot, below): ([f32; 3], bool),
    foe: &str,
    (thing, count, had): (&str, u32, u32),
) -> bool {
    let Some(entity) = find(world, foe, foot, below) else {
        return false;
    };
    if world.get::<Dead>(entity).is_none() || !(1..=999).contains(&count) || !named(thing) {
        return false;
    }
    let mut taken = world.get_mut::<Taken>(entity).unwrap();
    let was = taken.0.get(thing).copied().unwrap_or(0);
    if was != had || (was == 0 && taken.0.len() >= 32) {
        return false;
    }
    taken.0.insert(thing.into(), was.saturating_add(count));
    world.resource_mut::<Foes>().changed.push(foe.into());
    true
}

/// Has at least so many of each thing be gone from a foe, whether it is here or not.
pub fn strip(world: &mut World, foe: &str, gone: BTreeMap<String, u32>) {
    let mut foes = world.resource_mut::<Foes>();
    let Some(&entity) = foes.all.get(foe) else {
        foes.absent.insert(foe.into(), gone);
        return;
    };
    let mut taken = world.get_mut::<Taken>(entity).unwrap();
    let mut more = false;
    for (thing, count) in gone {
        let had = taken.0.entry(thing).or_default();
        more |= count > *had;
        *had = count.max(*had);
    }
    if more {
        world.resource_mut::<Foes>().changed.push(foe.into());
    }
}

/// Has one who is not here have all it was laid out with.
pub fn fill(world: &mut World, foe: &str) {
    world.resource_mut::<Foes>().absent.remove(foe);
}

/// In how many ticks one who is here is as laid out again, if nobody comes near.
pub fn rests(world: &World, foe: &str) -> Option<u64> {
    let foes = world.get_resource::<Foes>()?;
    let near = world.get::<Near>(*foes.all.get(foe)?)?;
    Some((near.0 + FADES).saturating_sub(foes.now))
}

/// Everyone on their feet whom any of `eyes` is near.
pub fn seen(world: &mut World, eyes: &[([f32; 3], bool)]) -> Vec<FoeState> {
    let mut all: Vec<_> = world
        .query_filtered::<(&Named, &Stood, Option<&Led>), Without<Dead>>()
        .iter(world)
        .filter(|(_, at, _)| eyes.iter().any(|&(foot, below)| at.shows(foot, below)))
        .map(|(n, at, led)| FoeState {
            id: n.id.clone(),
            kind: n.kind.clone(),
            led_by: led.map(|l| l.by),
            at: *at,
        })
        .collect();
    all.sort_by(|a, b| a.id.cmp(&b.id));
    all
}

/// A wolf's fate: only what it has lost, as its health is told of with it.
fn lost(gone: u32, dead: bool) -> Became {
    Became {
        limbs: Limbs {
            gone,
            ..Limbs::whole()
        },
        dead,
        taken: Vec::new(),
    }
}

fn fate(world: &World, id: &str) -> Fate {
    if creature::wolf(id).is_some() {
        let mut maimed = creature::maimed(world).into_iter();
        let was = maimed.find(|(wolf, ..)| wolf == id);
        return Fate {
            id: id.into(),
            was: was.map(|(_, gone, dead)| lost(gone, dead)),
        };
    }
    let entity = world.resource::<Foes>().all.get(id);
    let was = entity.map(|&e| Became {
        limbs: *world.get(e).unwrap(),
        dead: world.get::<Dead>(e).is_some(),
        taken: world
            .get::<Taken>(e)
            .unwrap()
            .0
            .clone()
            .into_iter()
            .collect(),
    });
    Fate { id: id.into(), was }
}

pub fn fates(world: &World) -> Vec<Fate> {
    let foes = world.resource::<Foes>();
    let maimed = creature::maimed(world).into_iter();
    foes.all
        .keys()
        .map(|id| fate(world, id))
        .chain(maimed.map(|(id, gone, dead)| Fate {
            id,
            was: Some(lost(gone, dead)),
        }))
        .collect()
}

/// What has changed since last asked.
pub fn news(world: &mut World) -> Vec<Fate> {
    let Some(mut foes) = world.get_resource_mut::<Foes>() else {
        return Vec::new();
    };
    let mut changed = std::mem::take(&mut foes.changed);
    changed.sort();
    changed.dedup();
    changed.iter().map(|id| fate(world, id)).collect()
}

/// Frees those whose page has fallen silent.
pub(crate) fn release(mut commands: Commands, mut foes: ResMut<Foes>, led: Query<(Entity, &Led)>) {
    foes.now += 1;
    for (entity, led) in &led {
        if foes.now > led.heard + SILENT {
            commands.entity(entity).remove::<Led>();
        }
    }
}

/// Puts those whom nobody has been near for long back as they were laid out.
pub(crate) fn forget(
    mut commands: Commands,
    mut foes: ResMut<Foes>,
    places: Query<&Place>,
    mut all: Query<(Entity, &Named, &Stood, &mut Near)>,
) {
    let now = foes.now;
    if !now.is_multiple_of(TICK_HZ.into()) {
        return;
    }
    for (entity, name, at, mut near) in &mut all {
        // One who followed someone out is forgotten in time, wherever it is.
        let block: Block = Place::new(at.foot).block();
        if at.below && places.iter().any(|p| p.block().near(block)) {
            near.0 = now;
        } else if now >= near.0 + FADES {
            commands.entity(entity).despawn();
            foes.all.remove(&name.id);
            foes.changed.push(name.id.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: ([f32; 3], bool) = ([0.0; 3], true);

    fn lord(pitch: f32) -> Vec<(Named, Stood)> {
        let (mut name, mut at) = one("beast 1", 3.0);
        name.kind = BEAST.into();
        at.pitch = pitch;
        vec![(name, at)]
    }

    fn blow(foe: &str, limb: usize, harm: f32, gone: u32) -> Blow {
        Blow {
            foe: foe.into(),
            limb,
            harm,
            gone,
        }
    }

    #[test]
    fn only_the_dead_are_raised_and_they_get_up_without_what_they_lost() {
        let mut world = world();
        let me = (1, HERE.0, HERE.1);
        let arm = 1 << 1;
        let of = |id: &str| vec![one(id, 3.0)];
        assert_eq!(lead(&mut world, me, of("0,0,1"), 1), ["0,0,1"]);
        assert!(lead(&mut world, me, of("0,0,1^"), 2).is_empty());
        lead(&mut world, me, of("0,0,1"), 3);
        strike(&mut world, HERE.0, HERE.1, &blow("0,0,1", 3, 6.0, arm));
        strike(&mut world, HERE.0, HERE.1, &blow("0,0,1", 1, 6.0, arm));
        assert!(search(&mut world, HERE, "0,0,1", ("coin", 2, 0)));
        assert_eq!(lead(&mut world, me, of("0,0,1^"), 4), ["0,0,1^"]);
        let up = fate(&world, "0,0,1^").was.unwrap();
        assert!(!up.dead && up.limbs.gone == arm);
        assert_eq!(up.limbs.health[1], WHOLE[1]);
        assert_eq!(up.taken, [("coin".into(), 2)]);
        assert!(fate(&world, "0,0,1").was.unwrap().dead);
    }

    #[test]
    fn a_necromancer_mends_by_what_it_drains_and_nobody_else_does() {
        let mut world = world();
        let me = (1, HERE.0, HERE.1);
        let boss = "1,2,necromancer";
        lead(&mut world, me, vec![one(boss, 3.0), one("0,0,1", 3.0)], 1);
        for id in [boss, "0,0,1"] {
            strike(&mut world, HERE.0, HERE.1, &blow(id, 1, 4.0, 0));
        }
        let mut chest = |id: &str, harm: f32| {
            let did = strike(&mut world, HERE.0, HERE.1, &blow(id, 0, harm, 0));
            (did, fate(&world, id).was.unwrap().limbs.health[1])
        };
        assert_eq!(chest("0,0,1", -0.4), (false, 1.0));
        assert_eq!(chest(boss, -9.0), (true, 3.0));
        chest(boss, -0.4);
        assert_eq!(chest(boss, -0.4), (true, 5.0));
        strike(&mut world, HERE.0, HERE.1, &blow(boss, 1, 6.0, 0));
        assert!(fate(&world, boss).was.unwrap().dead);
        assert!(!strike(&mut world, HERE.0, HERE.1, &blow(boss, 0, -0.4, 0)));
    }

    #[test]
    fn a_beast_loses_what_is_loose_is_whole_again_once_it_rests_and_dies_of_all_blows() {
        let mut world = world();
        let me = (1, HERE.0, HERE.1);
        lead(&mut world, me, lord(1.0), 1);
        let gores = |world: &mut World, harm, gone| {
            let blow = Blow {
                foe: "beast 1".into(),
                limb: 4,
                harm,
                gone,
            };
            strike(world, HERE.0, HERE.1, &blow);
            fate(world, "beast 1").was.unwrap()
        };
        let was = gores(&mut world, 900.0, BEAST_CUTS);
        assert_eq!(
            (was.limbs.health[0], was.limbs.gone, was.dead),
            (80.0, BEAST_LOOSE, false)
        );
        lead(&mut world, me, lord(0.0), 2);
        let was = fate(&world, "beast 1").was.unwrap();
        assert_eq!(
            (was.limbs.health[0], was.limbs.gone),
            (BEAST_HP, BEAST_LOOSE)
        );
        for _ in 0..3 {
            assert!(!gores(&mut world, 30.0, 0).dead);
        }
        let was = gores(&mut world, 30.0, 0);
        assert!(was.dead);
        assert_eq!(was.limbs.health[..4], [0.0, 3.0, 0.0, 0.0]);
        assert_eq!(gores(&mut world, 0.0, BEAST_CUTS).limbs.gone, BEAST_CUTS);
    }

    #[test]
    fn a_beast_another_page_takes_up_asleep_has_not_rested() {
        let mut world = world();
        lead(&mut world, (1, HERE.0, HERE.1), lord(1.0), 1);
        let blow = Blow {
            foe: "beast 1".into(),
            limb: 0,
            harm: 20.0,
            gone: 0,
        };
        strike(&mut world, HERE.0, HERE.1, &blow);
        lead(&mut world, (1, HERE.0, HERE.1), Vec::new(), 2);
        lead(&mut world, (2, HERE.0, HERE.1), lord(0.0), 3);
        let was = fate(&world, "beast 1").was.unwrap();
        assert_eq!(was.limbs.health[0], BEAST_HP - 20.0);
    }

    fn one(id: &str, x: f32) -> (Named, Stood) {
        let name = Named {
            id: id.into(),
            kind: "skeleton".into(),
        };
        let at = Stood {
            foot: [x, 0.0, 0.0],
            yaw: 0.0,
            pitch: 0.0,
            below: true,
        };
        (name, at)
    }

    fn world() -> World {
        let mut world = World::new();
        world.init_resource::<Foes>();
        world
    }

    fn hit(world: &mut World, limb: usize, harm: f32, gone: u32) -> Became {
        let blow = Blow {
            foe: "a".into(),
            limb,
            harm,
            gone,
        };
        assert!(strike(world, HERE.0, HERE.1, &blow));
        fate(world, "a").was.unwrap()
    }

    #[test]
    fn one_page_moves_a_foe_until_it_lets_go() {
        let mut w = world();
        assert_eq!(
            lead(&mut w, (1, HERE.0, true), vec![one("a", 1.0)], 0),
            ["a"]
        );
        assert!(lead(&mut w, (2, HERE.0, true), vec![one("a", 9.0)], 1).is_empty());
        let all = seen(&mut w, &[HERE]);
        assert_eq!((all[0].led_by, all[0].at.foot[0]), (Some(1), 1.0));
        lead(&mut w, (1, HERE.0, true), vec![], 2);
        assert_eq!(seen(&mut w, &[HERE])[0].led_by, None);
        assert_eq!(
            lead(&mut w, (2, HERE.0, true), vec![one("a", 9.0)], 3),
            ["a"]
        );
        assert!(seen(&mut w, &[([0.0; 3], false), ([99.0; 3], true)]).is_empty());
    }

    #[test]
    fn a_page_that_falls_silent_moves_nobody() {
        let mut w = world();
        lead(&mut w, (1, HERE.0, true), vec![one("a", 1.0)], 0);
        let mut s = Schedule::default();
        s.add_systems(release);
        (0..SILENT).for_each(|_| s.run(&mut w));
        assert_eq!(seen(&mut w, &[HERE])[0].led_by, Some(1));
        s.run(&mut w);
        assert_eq!(seen(&mut w, &[HERE])[0].led_by, None);
    }

    #[test]
    fn nobody_moves_one_from_afar_or_under_a_name_that_is_none() {
        let mut w = world();
        let mut odd = one("a", f32::NAN);
        assert!(
            lead(
                &mut w,
                (1, HERE.0, true),
                vec![odd.clone(), one("b", 80.0), one("", 1.0)],
                0
            )
            .is_empty()
        );
        odd.1.foot[0] = 1.0;
        odd.1.below = false;
        assert!(lead(&mut w, (1, HERE.0, true), vec![odd], 0).is_empty());
        assert!(fates(&w).is_empty());
    }

    #[test]
    fn blows_of_all_add_up_until_it_falls() {
        let mut w = world();
        lead(&mut w, (1, HERE.0, true), vec![one("a", 1.0)], 0);
        assert!(!hit(&mut w, 1, 3.0, 0).dead);
        let was = hit(&mut w, 1, 2.0, 0);
        assert!(was.dead && was.limbs.health[1] == 0.0);
        assert!(seen(&mut w, &[HERE]).is_empty());
        assert!(lead(&mut w, (1, HERE.0, true), vec![one("a", 1.0)], 5).is_empty());
        assert_eq!(news(&mut w).len(), 1);
        assert!(news(&mut w).is_empty());
    }

    #[test]
    fn a_hand_comes_off_only_once_it_is_ruined_and_a_head_kills() {
        let mut w = world();
        lead(&mut w, (1, HERE.0, true), vec![one("a", 1.0)], 0);
        // The left forearm at its middle, with the hand past it.
        let cut = 1 << 5 | 1 << 6 | 1 << 7;
        assert_eq!(hit(&mut w, 5, 1.0, cut).limbs.gone, 0);
        let was = hit(&mut w, 5, 1.0, cut);
        assert_eq!(was.limbs.gone, cut);
        assert_eq!((was.limbs.health[5], was.limbs.health[7]), (1.0, 0.0));
        assert!(!was.dead);
        assert!(hit(&mut w, 0, 3.0, cut | 1).dead);
    }

    #[test]
    fn what_a_dead_one_had_goes_to_whoever_is_first() {
        let mut w = world();
        lead(&mut w, (1, HERE.0, true), vec![one("a", 1.0)], 0);
        assert!(!search(&mut w, HERE, "a", ("coin", 3, 0)), "it stands");
        hit(&mut w, 0, 6.0, 0);
        assert!(search(&mut w, HERE, "a", ("coin", 3, 0)));
        assert!(!search(&mut w, HERE, "a", ("coin", 3, 0)));
        assert!(search(&mut w, HERE, "a", ("coin", 1, 3)));
        assert!(!search(&mut w, ([99.0; 3], true), "a", ("coin", 1, 4)));
        assert_eq!(fate(&w, "a").was.unwrap().taken, [("coin".into(), 4)]);
    }

    #[test]
    fn what_is_gone_from_one_who_is_not_here_is_gone_when_they_are() {
        let mut w = world();
        let gone = |n| BTreeMap::from([("coin".to_owned(), n)]);
        strip(&mut w, "a", gone(3));
        strip(&mut w, "b", gone(3));
        fill(&mut w, "b");
        assert_eq!(rests(&w, "a"), None);
        lead(
            &mut w,
            (1, HERE.0, true),
            vec![one("a", 1.0), one("b", 1.0)],
            0,
        );
        assert_eq!(rests(&w, "a"), Some(FADES));
        assert_eq!(fate(&w, "a").was.unwrap().taken, [("coin".into(), 3)]);
        assert!(fate(&w, "b").was.unwrap().taken.is_empty());
        news(&mut w);
        strip(&mut w, "a", gone(2));
        assert!(news(&mut w).is_empty());
        strip(&mut w, "a", gone(5));
        hit(&mut w, 0, 6.0, 0);
        assert!(!search(&mut w, HERE, "a", ("coin", 1, 3)));
        assert!(search(&mut w, HERE, "a", ("coin", 1, 5)));
    }

    #[test]
    fn one_whom_nobody_has_been_near_for_long_is_as_laid_out() {
        let mut w = world();
        lead(&mut w, (1, HERE.0, true), vec![one("a", 1.0)], 0);
        let by = w.spawn(Place::new([0.0; 3])).id();
        let mut s = Schedule::default();
        s.add_systems((release, forget).chain());
        (0..FADES + 60).for_each(|_| s.run(&mut w));
        assert_eq!(fates(&w).len(), 1);
        w.despawn(by);
        news(&mut w);
        (0..FADES + 60).for_each(|_| s.run(&mut w));
        assert_eq!(
            news(&mut w),
            [Fate {
                id: "a".into(),
                was: None
            }]
        );
    }
}
