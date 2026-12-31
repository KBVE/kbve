//! The dungeon as the zone knows it: who is where in it, and what is not as it
//! was laid out. Its walls are each page's own to keep to.

use std::collections::BTreeMap;

use bevy_ecs::prelude::*;

use crate::zone::{RUN, TICK_HZ};

/// A block's side in metres, as `SPAN` in src/dungeon.ts, and how many lie from
/// one level to the next, as `APART` in src/stairs.ts.
pub const SPAN: f32 = 38.4;
pub const APART: f32 = 64.0;

/// How far a page may be ahead of a run, metres, and how many ticks go between
/// two leaps further than that: to an altar, or with a lift.
const LEAD: f32 = 12.0;
const LEAPS: u32 = 3 * TICK_HZ;

/// How many blocks off a thing one may mark may be, and how far a block with
/// marks is from everyone when it begins to be forgotten.
const REACH: i32 = 2;
/// Ticks after which what nobody is near is as it was laid out.
pub const FADES: u64 = 30 * 60 * TICK_HZ as u64;
/// The most marks there are, and the longest id.
pub const MOST: usize = 4096;
const LONG: usize = 48;

/// Where a player is in the dungeon.
#[derive(Component, Clone, Copy, Debug)]
pub struct Place {
    pub foot: [f32; 3],
    /// Metres they may still go this instant, and ticks until they may leap.
    rein: f32,
    wait: u32,
}

impl Place {
    pub fn new(foot: [f32; 3]) -> Self {
        Self {
            foot,
            rein: LEAD,
            wait: 0,
        }
    }

    pub fn tick(&mut self) {
        self.rein = (self.rein + 1.2 * RUN / TICK_HZ as f32).min(LEAD);
        self.wait = self.wait.saturating_sub(1);
    }

    /// Goes to `foot`, if they could have. Stairs lead to the same place on
    /// another level, so whole levels do not count.
    pub fn go(&mut self, foot: [f32; 3]) {
        let level = SPAN * APART;
        let dx = foot[0] - self.foot[0];
        let far = (dx - (dx / level).round() * level).hypot(foot[2] - self.foot[2]);
        if far <= self.rein {
            self.rein -= far;
        } else if self.wait == 0 {
            self.wait = LEAPS;
        } else {
            return;
        }
        self.foot = foot;
    }

    pub fn block(&self) -> Block {
        Block(
            (self.foot[0] / SPAN).floor() as i32,
            (self.foot[2] / SPAN).floor() as i32,
        )
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block(pub i32, pub i32);

impl Block {
    pub fn near(self, other: Self) -> bool {
        self.0.abs_diff(other.0).max(self.1.abs_diff(other.1)) <= REACH as u32
    }

    /// The block a thing's id begins with.
    pub fn of(id: &str) -> Option<Self> {
        let mut parts = id.split(',');
        Some(Self(
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Blows,
    Door,
    Taken,
    Worked,
    Hung,
}

/// How a thing in the dungeon is other than it was laid out: 0 for not at all.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Mark {
    pub id: String,
    pub kind: Kind,
    pub value: i32,
    pub at: Option<[f32; 3]>,
}

/// The tick at which it is as laid out again, if nobody comes near.
#[derive(Component, Clone, Copy)]
pub struct Until(u64);

#[derive(Resource, Default)]
pub struct Marks {
    all: BTreeMap<(String, Kind), Entity>,
    pub faded: Vec<Mark>,
    now: u64,
}

impl Mark {
    fn sound(mut self) -> Option<Self> {
        let named = !self.id.is_empty()
            && self.id.len() <= LONG
            && self.id.bytes().all(|b| b.is_ascii_graphic() || b == b' ');
        let placed = self.at.is_some_and(|at| at.iter().all(|v| v.is_finite()));
        if self.kind != Kind::Hung {
            self.at = None;
        }
        self.value = match self.kind {
            Kind::Blows => self.value.clamp(0, 99),
            Kind::Door => self.value.signum(),
            Kind::Taken | Kind::Worked | Kind::Hung => i32::from(self.value != 0),
        };
        (named && (self.kind != Kind::Hung || self.value == 0 || placed)).then_some(self)
    }
}

pub fn mark(world: &mut World, by: &Place, mark: Mark, tick: u64) -> Option<Mark> {
    let mut mark = mark.sound()?;
    let here = by.block();
    // One on a stair or put up by someone has no block in its id.
    let block = match (mark.at, Block::of(&mark.id)) {
        (Some(at), _) => Place::new(at).block(),
        (None, Some(block)) => block,
        (None, None) => here,
    };
    let key = (mark.id.clone(), mark.kind);
    let had = world.resource::<Marks>().all.get(&key).copied();
    let was = had.and_then(|e| world.get::<Mark>(e)).cloned();
    if !block.near(here) {
        // Whoever told of it is put right.
        return Some(was.unwrap_or(Mark { value: 0, ..mark }));
    }
    if let (Kind::Blows, Some(was)) = (mark.kind, &was) {
        mark.value = mark.value.max(was.value);
    }
    if was.as_ref() == Some(&mark) {
        return None;
    }
    match had {
        Some(entity) if mark.value == 0 => {
            world.despawn(entity);
            world.resource_mut::<Marks>().all.remove(&key);
        }
        Some(entity) => {
            world
                .entity_mut(entity)
                .insert((mark.clone(), Until(tick + FADES)));
        }
        None if mark.value == 0 => {}
        None if world.resource::<Marks>().all.len() >= MOST => {
            return Some(Mark { value: 0, ..mark });
        }
        None => {
            let entity = world.spawn((mark.clone(), block, Until(tick + FADES))).id();
            world.resource_mut::<Marks>().all.insert(key, entity);
        }
    }
    Some(mark)
}

/// What a page asks for what a thing in the dungeon holds with, before its id.
const HELD: &str = "loot ";

/// Has one who is by a thing have what it holds, unless somebody has. It is
/// marked `Worked` for that, and fades with the rest of its block.
pub fn empty(world: &mut World, by: &Place, name: &str, tick: u64) -> Option<Mark> {
    let mark = Mark {
        id: name.strip_prefix(HELD)?.into(),
        kind: Kind::Worked,
        value: 1,
        at: None,
    }
    .sound()?;
    let block = Block::of(&mark.id).filter(|b| b.near(by.block()))?;
    let key = (mark.id.clone(), mark.kind);
    let marks = world.resource::<Marks>();
    if marks.all.contains_key(&key) || marks.all.len() >= MOST {
        return None;
    }
    let entity = world.spawn((mark.clone(), block, Until(tick + FADES))).id();
    world.resource_mut::<Marks>().all.insert(key, entity);
    Some(mark)
}

/// How a thing in the dungeon is, 0 for as it was laid out.
pub fn value(world: &World, id: &str, kind: Kind) -> i32 {
    let key = (id.to_owned(), kind);
    let of = world.get_resource::<Marks>().and_then(|m| m.all.get(&key));
    of.and_then(|e| world.get::<Mark>(*e))
        .map_or(0, |m| m.value)
}

/// Has a thing be as another zone had it for `left` more ticks; tells how it is if that is new.
pub fn recall(world: &mut World, id: &str, (kind, most): (Kind, i32), left: u64) -> Option<Mark> {
    let block = Block::of(id)?;
    let mark = Mark {
        id: id.into(),
        kind,
        value: most,
        at: None,
    };
    let mark = mark.sound()?;
    let marks = world.get_resource::<Marks>()?;
    if mark.value <= value(world, id, kind) {
        return None;
    }
    let until = Until(marks.now + left);
    let key = (mark.id.clone(), mark.kind);
    if let Some(&entity) = marks.all.get(&key) {
        world.get_mut::<Mark>(entity)?.value = mark.value;
    } else if marks.all.len() < MOST {
        let entity = world.spawn((mark.clone(), block, until)).id();
        world.resource_mut::<Marks>().all.insert(key, entity);
    } else {
        return None;
    }
    Some(mark)
}

/// Puts back what nobody has been near for long.
pub fn fade(
    mut commands: Commands,
    mut marks: ResMut<Marks>,
    places: Query<&Place>,
    mut all: Query<(Entity, &Mark, &Block, &mut Until)>,
) {
    marks.now += 1;
    let now = marks.now;
    if !now.is_multiple_of(TICK_HZ.into()) {
        return;
    }
    for (entity, mark, block, mut until) in &mut all {
        if places.iter().any(|p| p.block().near(*block)) {
            until.0 = now + FADES;
        } else if now >= until.0 {
            commands.entity(entity).despawn();
            marks.all.remove(&(mark.id.clone(), mark.kind));
            marks.faded.push(Mark {
                value: 0,
                ..mark.clone()
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Zone;

    fn blows(id: &str, value: i32) -> Mark {
        Mark {
            id: id.into(),
            kind: Kind::Blows,
            value,
            at: None,
        }
    }

    #[test]
    fn one_goes_at_a_run_and_leaps_only_now_and_then() {
        let mut place = Place::new([0.0; 3]);
        let level = SPAN * APART;
        place.go([level + 2.0, 0.0, 0.0]);
        assert_eq!(place.foot[0], level + 2.0);
        place.go([0.0, 0.0, 300.0]);
        assert_eq!(place.foot[2], 300.0);
        place.go([0.0, 0.0, 600.0]);
        assert_eq!(place.foot[2], 300.0);
        (0..LEAPS).for_each(|_| place.tick());
        place.go([0.0, 0.0, 600.0]);
        assert_eq!(place.foot[2], 600.0);
    }

    #[test]
    fn what_a_thing_holds_goes_to_one_who_is_by_it() {
        let mut zone = Zone::default();
        zone.delve(1, [1.0, 0.0, 1.0]);
        zone.delve(2, [2.0, 0.0, 1.0]);
        zone.join(3, [1.0, 0.0, 1.0]);
        assert_eq!(zone.claim(3, "loot 0,0,3"), None);
        assert_eq!(zone.claim(1, "loot 9,0,3"), None);
        assert_eq!(zone.claim(1, "loot chest"), None);
        let emptied = Mark {
            kind: Kind::Worked,
            ..blows("0,0,3", 1)
        };
        assert_eq!(zone.claim(1, "loot 0,0,3"), Some(Some(emptied.clone())));
        assert_eq!(zone.claim(2, "loot 0,0,3"), None);
        assert_eq!(zone.claim(1, "loot 0,0,3"), None);
        assert_eq!(zone.marks(), [emptied]);
    }

    #[test]
    fn a_mark_is_made_by_whoever_is_near_and_blows_only_add_up() {
        let mut zone = Zone::default();
        zone.delve(1, [1.0, 0.0, 1.0]);
        zone.join(2, [13.0, 0.0, 40.0]);
        assert_eq!(zone.mark(1, blows("0,0,3", 2)), Some(blows("0,0,3", 2)));
        assert_eq!(zone.mark(1, blows("0,0,3", 1)), None);
        assert_eq!(zone.mark(2, blows("0,0,3", 5)), None);
        assert_eq!(zone.mark(1, blows("9,0,3", 5)), Some(blows("9,0,3", 0)));
        assert_eq!(zone.mark(1, blows("", 5)), None);
        let hung = |at| Mark {
            kind: Kind::Hung,
            at,
            ..blows("put 1.0", 1)
        };
        assert_eq!(zone.mark(1, hung(None)), None);
        assert_eq!(zone.mark(1, hung(Some([f32::NAN; 3]))), None);
        assert!(zone.mark(1, hung(Some([2.0; 3]))).is_some());
        assert_eq!(zone.marks().len(), 2);
        assert_eq!(
            zone.mark(
                1,
                Mark {
                    value: 0,
                    ..hung(None)
                }
            )
            .unwrap()
            .value,
            0
        );
        assert_eq!(zone.marks(), [blows("0,0,3", 2)]);
    }

    #[test]
    fn what_another_zone_knew_is_so_for_as_long_as_was_left_of_it() {
        let mut world = World::new();
        assert_eq!(recall(&mut world, "0,0,3", (Kind::Blows, 3), 90), None);
        world.init_resource::<Marks>();
        assert_eq!(recall(&mut world, "put 1", (Kind::Blows, 3), 90), None);
        assert_eq!(recall(&mut world, "0,0,3", (Kind::Blows, 0), 90), None);
        assert_eq!(
            recall(&mut world, "0,0,3", (Kind::Blows, 3), 90),
            Some(blows("0,0,3", 3))
        );
        assert_eq!(recall(&mut world, "0,0,3", (Kind::Blows, 2), 900), None);
        assert_eq!(value(&world, "0,0,3", Kind::Blows), 3);
        let mut fades = Schedule::default();
        fades.add_systems(fade);
        (0..89).for_each(|_| fades.run(&mut world));
        assert!(world.resource::<Marks>().faded.is_empty());
        fades.run(&mut world);
        assert_eq!(world.resource::<Marks>().faded, [blows("0,0,3", 0)]);
        assert_eq!(value(&world, "0,0,3", Kind::Blows), 0);

        // One who comes near has it stay.
        recall(&mut world, "0,0,3", (Kind::Blows, 3), 90);
        world.spawn(Place::new([0.0; 3]));
        (0..200).for_each(|_| fades.run(&mut world));
        assert_eq!(value(&world, "0,0,3", Kind::Blows), 3);
    }

    #[test]
    fn what_nobody_is_near_for_long_is_as_it_was() {
        let mut world = World::new();
        world.init_resource::<Marks>();
        let place = Place::new([0.0; 3]);
        let by = world.spawn(place).id();
        mark(&mut world, &place, blows("0,0,3", 2), 0);
        let mut fades = Schedule::default();
        fades.add_systems(fade);
        let mut run = |world: &mut World, ticks| (0..ticks).for_each(|_| fades.run(world));
        run(&mut world, FADES * 2);
        assert!(world.resource::<Marks>().faded.is_empty());
        world.despawn(by);
        run(&mut world, FADES - 60);
        assert!(world.resource::<Marks>().faded.is_empty());
        run(&mut world, 120);
        assert_eq!(world.resource::<Marks>().faded, [blows("0,0,3", 0)]);
        assert!(world.resource::<Marks>().all.is_empty());
    }
}
