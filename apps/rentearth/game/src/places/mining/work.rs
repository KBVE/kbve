//! Mining itself, the same for anyone with a bag and two hands: a vein asked
//! for is walked up to and struck, blow after blow, and each go of it takes
//! ore out of the vein into the bag, pays experience and wears the pick.

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use bevy::prelude::*;
use bevy_skills::Standing;
use kbve_i18n::I18n;

use super::lode::{Key, Kind, Kinds, PROFESSION};
use super::rock::{Dice, Rock, SHAPES};
use crate::actors::figure::Figure;
use crate::actors::model::Weapon;
use crate::actors::people::Player;
use crate::items::cooking::{Galley, Skills};
use crate::items::inventory::{Bag, stow};
use crate::items::kinds::{Item, ItemDefs};
use crate::items::loose::Shed;
use crate::ui::language::keys::mining as words;

/// Seconds a blow takes, and into it the pick lands.
pub const SWING: f32 = 1.15;
pub const LANDS: f32 = 0.56;
/// Metres off a vein's face it may be asked for, and off it the miner stands.
pub const REACH: f32 = 4.0;
pub const STANDS: f32 = 0.85;
/// Metres a second the miner closes on where they stand.
const CLOSES: f32 = 2.2;
/// How much slower a ruined pick digs.
const BLUNT: f32 = 0.5;
/// Seconds the pick takes to come up and to be let down.
pub const BRINGS: f32 = 0.3;

/// A vein that stands in the world.
#[derive(Component, Clone, Copy, Debug)]
pub struct Vein {
    pub key: Key,
    pub kind: usize,
    pub shape: usize,
}

/// `who` sets about mining `vein`, if they can.
#[derive(Message, Clone, Copy, Debug)]
pub struct Mine {
    pub who: Entity,
    pub vein: Entity,
}

/// A pick has landed.
#[derive(Message, Clone, Copy, Debug)]
pub struct Blow {
    pub at: Vec3,
    /// The way the rock faces.
    pub out: Vec3,
    pub kind: usize,
    /// Ore came of it.
    pub paid: bool,
}

/// On a figure mining.
#[derive(Component, Clone, Debug)]
pub struct Mining {
    pub vein: Entity,
    pub kind: usize,
    /// Seconds into this blow, and how far the go is through.
    pub t: f32,
    pub through: f32,
    /// How far the arms have come to it, and whether it is over.
    pub weight: f32,
    pub done: bool,
    landed: bool,
}

/// What has been dug out of the world: how much of each vein, and when last,
/// in seconds of the Unix epoch.
#[derive(Resource, Clone, Debug, Default)]
pub struct Veins(pub HashMap<Key, (u32, u64)>);

impl Veins {
    /// Ore left in it.
    pub fn left(&self, key: Key, kind: &Kind, now: u64) -> u32 {
        match self.0.get(&key) {
            Some((taken, at)) if now < at + renews(key, kind) => kind.holds.saturating_sub(*taken),
            _ => kind.holds,
        }
    }

    /// Takes up to `n`, as much as it has.
    fn take(&mut self, key: Key, kind: &Kind, n: u32, now: u64) -> u32 {
        let left = self.left(key, kind, now);
        let taken = n.min(left);
        self.0.insert(key, (kind.holds - left + taken, now));
        taken
    }
}

/// Seconds after it was last worked that a vein is whole.
fn renews(key: Key, kind: &Kind) -> u64 {
    let off = (key.roll(21) * 2.0 - 1.0) * kind.varies as f32;
    (kind.renews as f32 + off).max(1.0) as u64
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// The rocks' shapes, as a miner is stood off them.
#[derive(Resource)]
pub struct Shapes(pub Vec<Rock>);

impl Default for Shapes {
    fn default() -> Self {
        Self((0..SHAPES).map(Rock::shaped).collect())
    }
}

impl Shapes {
    /// Metres from a vein's middle to its face toward `way`, level.
    pub fn girth(&self, vein: &Vein, at: &Transform, way: Vec3) -> f32 {
        let Some(rock) = self.0.get(vein.shape) else {
            return 1.0;
        };
        let local = (at.rotation.inverse() * way).with_y(0.0);
        rock.girth(local.normalize_or(Vec3::Z)) * at.scale.x
    }
}

/// The pick a bag has for a vein: its own id, and whether it is sound. The
/// soundest of what will do, and any pickaxe will.
fn pick(bag: &Bag, kind: &Kind, defs: &ItemDefs) -> Option<(bevy_inventory::grid::ItemId, f32)> {
    bag.0
        .iter()
        .filter(|(_, placed)| {
            let key = &placed.item.key;
            kind.tools.contains(key) || key.ends_with("pickaxe")
        })
        .map(|(id, placed)| (id, placed.item.condition(defs.get(&placed.item.key))))
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

/// Whether a figure has both hands and its feet under it.
fn free(figure: &Figure) -> bool {
    !(figure.seated
        || figure.climb.is_some()
        || figure.fallen.is_some()
        || figure.rolling.is_some()
        || figure.sliding.is_some())
}

pub fn named(defs: &ItemDefs, key: &str) -> String {
    defs.get(key)
        .map_or_else(|| key.to_owned(), |def| def.name.clone())
}

type Asker<'a> = (
    &'a Transform,
    &'a Figure,
    &'a Bag,
    Option<&'a Skills>,
    Option<&'a mut Weapon>,
    Option<&'a Mining>,
    Has<Player>,
);

/// Those asked to mine begin, if they can; a player who cannot is told why.
#[allow(clippy::too_many_arguments)]
pub(super) fn begin(
    mut commands: Commands,
    mut asks: MessageReader<Mine>,
    defs: Res<ItemDefs>,
    tongue: Res<I18n>,
    shapes: Res<Shapes>,
    worked: Res<Veins>,
    mut galley: ResMut<Galley>,
    veins: Query<(&Vein, &Transform), Without<Figure>>,
    mut askers: Query<Asker>,
) {
    for ask in asks.read() {
        let (Ok((vein, there)), Ok((at, figure, bag, skills, weapon, mining, player))) =
            (veins.get(ask.vein), askers.get_mut(ask.who))
        else {
            continue;
        };
        if mining.is_some_and(|m| m.vein == ask.vein && !m.done) {
            continue;
        }
        let kinds = Kinds::get();
        let kind = &kinds.all[vein.kind];
        let off = (at.translation - there.translation).with_y(0.0);
        let way = off.normalize_or(Vec3::Z);
        let far = off.length() - shapes.girth(vein, there, way);
        let high = (at.translation.y - there.translation.y).abs();
        if far > REACH || high > REACH || !free(figure) {
            continue;
        }
        let level = match skills {
            Some(skills) => kinds.curve.level_for_xp(skills.xp(PROFESSION)),
            None => kinds.hired,
        };
        let refusal = if pick(bag, kind, &defs).is_none() {
            Some(tongue.get(words::NO_TOOL).to_string())
        } else if kind.practice.standing(level) == Standing::Beyond {
            let args: [(&str, &dyn std::fmt::Display); 2] = [
                ("ore", &named(&defs, &kind.ore)),
                ("level", &kind.practice.required),
            ];
            Some(tongue.fmt(words::BEYOND, &args))
        } else if worked.left(vein.key, kind, now()) == 0 {
            Some(tongue.get(words::EMPTY).to_string())
        } else {
            None
        };
        if let Some(refusal) = refusal {
            if player {
                galley.say(refusal, true);
            }
            continue;
        }
        if let Some(mut weapon) = weapon
            && weapon.drawn
        {
            weapon.drawn = false;
        }
        let mut who = commands.entity(ask.who);
        who.insert(Mining {
            vein: ask.vein,
            kind: vein.kind,
            t: 0.0,
            through: 0.0,
            weight: mining.map_or(0.0, |m| m.weight),
            done: false,
            landed: false,
        });
        // A hand for hire knows the trade.
        if skills.is_none() {
            let xp = kinds.curve.xp_for_level(kinds.hired);
            who.insert(Skills(HashMap::from([(PROFESSION.to_string(), xp)])));
        }
    }
}

type Miner<'a> = (
    Entity,
    &'a mut Transform,
    &'a mut Figure,
    &'a mut Bag,
    &'a mut Skills,
    &'a mut Mining,
    Has<Player>,
);

/// Every miner at their vein: stood to it, striking it, and paid.
#[allow(clippy::too_many_arguments)]
pub(super) fn work(
    mut commands: Commands,
    time: Res<Time>,
    defs: Res<ItemDefs>,
    tongue: Res<I18n>,
    shapes: Res<Shapes>,
    mut worked: ResMut<Veins>,
    mut galley: ResMut<Galley>,
    mut blows: MessageWriter<Blow>,
    mut shed: MessageWriter<Shed>,
    veins: Query<(&Vein, &Transform), Without<Figure>>,
    mut miners: Query<Miner>,
    mut dice: Local<Option<Dice>>,
) {
    let dt = time.delta_secs();
    let kinds = Kinds::get();
    for (who, mut at, mut figure, mut bag, mut skills, mut mining, player) in &mut miners {
        if mining.done {
            mining.weight -= dt / BRINGS;
            if mining.weight <= 0.0 {
                commands.entity(who).remove::<Mining>();
            }
            continue;
        }
        mining.weight = (mining.weight + dt / BRINGS).min(1.0);
        let Ok((vein, there)) = veins.get(mining.vein) else {
            mining.done = true;
            continue;
        };
        let kind = &kinds.all[vein.kind];
        let off = (at.translation - there.translation).with_y(0.0);
        let way = off.normalize_or(Vec3::Z);
        let girth = shapes.girth(vein, there, way);
        let tool = pick(&bag, kind, &defs);
        let (true, Some((tool, sound))) =
            (off.length() - girth <= REACH + 0.5 && free(&figure), tool)
        else {
            mining.done = true;
            continue;
        };
        let stand = there.translation + way * (girth + STANDS);
        let left = stand.xz() - at.translation.xz();
        let step = left.clamp_length_max(CLOSES * dt);
        if step.length_squared() > 1e-8 {
            at.translation.x += step.x;
            at.translation.z += step.y;
        }
        figure.yaw = way.x.atan2(way.z);
        figure.speed = match left.length() > 0.1 {
            true => CLOSES,
            false => 0.0,
        };
        if left.length() > 0.25 {
            continue;
        }
        let level = kinds.curve.level_for_xp(skills.xp(PROFESSION));
        let pace = if sound > 0.0 { 1.0 } else { BLUNT };
        mining.through += dt * pace / kind.practice.secs(kind.secs, level);
        mining.t += dt;
        let struck = mining.t >= SWING * LANDS && !mining.landed;
        if mining.t >= SWING {
            mining.t -= SWING;
            mining.landed = false;
        }
        if !struck {
            continue;
        }
        mining.landed = true;
        let paid = mining.through >= 1.0;
        blows.write(Blow {
            at: there.translation + way * girth + Vec3::Y * super::rock::STRUCK * there.scale.x,
            out: way,
            kind: vein.kind,
            paid,
        });
        if !paid {
            continue;
        }
        mining.through -= 1.0;
        let dice = dice.get_or_insert_with(|| Dice(now() ^ who.to_bits()));
        let more = u32::from(dice.roll() < kind.practice.spare_chance(level));
        let got = worked.take(vein.key, kind, kind.yields + more, now());
        let mut drops = vec![Item::many(&kind.ore, got)];
        for (extra, n, chance) in &kind.extras {
            if dice.roll() < *chance {
                drops.push(Item::many(extra, *n));
            }
        }
        if got == 0 {
            drops.clear();
        }
        let mut full = false;
        for drop in drops {
            if let Err(item) = stow(&mut bag, drop, &defs) {
                full = true;
                let at = at.translation - way * -0.4;
                shed.write(Shed { item, at });
            }
        }
        let mut blunted = false;
        if sound > 0.0
            && dice.roll() >= kind.practice.care_chance(level)
            && let Some(pick) = bag.0.get_mut(tool)
        {
            pick.wear += 1;
            blunted = pick.condition(defs.get(&pick.key)) <= 0.0;
        }
        let learnt = match got {
            0 => 0,
            _ => kind.practice.xp(kind.xp, level),
        };
        *skills.0.entry(PROFESSION.to_string()).or_default() += u64::from(learnt);
        let after = kinds.curve.level_for_xp(skills.xp(PROFESSION));
        let empty = worked.left(vein.key, kind, now()) == 0;
        mining.done = empty || full;
        if !player {
            continue;
        }
        let ore = named(&defs, &kind.ore);
        let args: [(&str, &dyn std::fmt::Display); 4] = [
            ("count", &got),
            ("ore", &ore),
            ("xp", &learnt),
            ("level", &after),
        ];
        match () {
            _ if full => galley.say(tongue.get(words::FULL).to_string(), true),
            _ if after > level => galley.say(tongue.fmt(words::ROSE, &args), false),
            _ if blunted => galley.say(tongue.get(words::BLUNT).to_string(), true),
            _ if empty => galley.say(tongue.get(words::EMPTY).to_string(), false),
            _ => galley.say(tongue.fmt(words::TOOK, &args), false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn key(n: i64) -> Key {
        Key {
            seed: 7,
            cell: bevy::math::I64Vec3::new(n, 2, 3),
        }
    }

    fn kind(of: &str) -> usize {
        let found = Kinds::get().all.iter().position(|k| k.r#ref == of);
        found.unwrap_or_else(|| panic!("no {of}"))
    }

    fn mine(app: &mut App, of: &str, held: &[&str]) -> (Entity, Entity) {
        let mut bag = Bag::default();
        let defs = ItemDefs::read();
        for item in held {
            stow(&mut bag, Item::new(item), &defs).unwrap();
        }
        let vein = Vein {
            key: key(1),
            kind: kind(of),
            shape: 0,
        };
        let vein = app.world_mut().spawn((vein, Transform::default())).id();
        let at = Transform::from_xyz(0.0, 0.0, 3.0);
        let who = app.world_mut().spawn((at, Figure::default(), bag)).id();
        app.world_mut().write_message(Mine { who, vein });
        (who, vein)
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::from_secs_f32(1.0 / 60.0),
            ))
            .insert_resource(ItemDefs::read())
            .insert_resource(crate::ui::language::words("en"))
            .init_resource::<Galley>()
            .init_resource::<Veins>()
            .init_resource::<Shapes>()
            .add_message::<Mine>()
            .add_message::<Blow>()
            .add_message::<Shed>()
            .add_systems(Update, (begin, work).chain());
        app
    }

    fn run(app: &mut App, secs: f32) {
        for _ in 0..(secs * 60.0) as usize {
            app.update();
        }
    }

    fn count(app: &App, who: Entity, key: &str) -> u32 {
        crate::items::cooking::count(app.world().get::<Bag>(who).unwrap(), key)
    }

    #[test]
    fn anyone_with_a_pick_mines_a_vein_out_and_it_grows_back() {
        let mut app = app();
        let (who, _) = mine(&mut app, "coal-vein", &["pickaxe"]);
        run(&mut app, 12.0);
        let got = count(&app, who, "coal");
        let kind = &Kinds::get().all[kind("coal-vein")];
        assert!(got >= kind.yields, "{got}");
        let at = app.world().get::<Transform>(who).unwrap().translation;
        assert!(at.z < 2.9, "walked up to it: {at}");
        assert!(app.world().get::<Skills>(who).unwrap().xp(PROFESSION) > 0);
        run(&mut app, 120.0);
        assert_eq!(
            count(&app, who, "coal"),
            kind.holds,
            "all of it and no more"
        );
        assert!(app.world().get::<Mining>(who).is_none(), "put the pick up");
        let veins = app.world().resource::<Veins>();
        assert_eq!(veins.left(key(1), kind, now()), 0);
        let after = now() + u64::from(kind.renews + kind.varies) + 1;
        assert_eq!(veins.left(key(1), kind, after), kind.holds);
        assert_eq!(veins.left(key(2), kind, now()), kind.holds, "only that one");
    }

    #[test]
    fn nobody_mines_bare_handed_from_afar_or_past_their_skill() {
        let mut app = app();
        let (bare, _) = mine(&mut app, "coal-vein", &[]);
        let (far, vein) = mine(&mut app, "coal-vein", &["pickaxe"]);
        app.world_mut()
            .get_mut::<Transform>(far)
            .unwrap()
            .translation
            .z = 30.0;
        let (green, _) = mine(&mut app, "adamantine-vein", &["pickaxe"]);
        app.world_mut().entity_mut(green).insert(Skills::default());
        let (able, _) = mine(&mut app, "adamantine-vein", &["pickaxe"]);
        app.update();
        for who in [bare, far, green] {
            assert!(app.world().get::<Mining>(who).is_none());
        }
        assert!(app.world().get::<Mining>(able).is_some(), "a hired hand");
        app.world_mut().despawn(vein);
        run(&mut app, 1.0);
    }

    #[test]
    fn a_pick_wears_and_a_ruined_one_still_digs_slower() {
        let mut app = app();
        let (who, _) = mine(&mut app, "coal-vein", &["pickaxe"]);
        app.update();
        app.world_mut().entity_mut(who).insert(Skills::default());
        run(&mut app, 12.0);
        let bag = app.world().get::<Bag>(who).unwrap();
        let worn = bag.0.iter().find(|(_, p)| p.item.key == "pickaxe").unwrap();
        assert!(worn.1.item.wear > 0);
        let quick = count(&app, who, "coal");

        let mut app = self::app();
        let (who, _) = mine(&mut app, "coal-vein", &["pickaxe"]);
        let mut bag = app.world_mut().get_mut::<Bag>(who).unwrap();
        let id = bag.0.iter().next().unwrap().0;
        bag.0.get_mut(id).unwrap().wear = u32::MAX / 2;
        app.update();
        app.world_mut().entity_mut(who).insert(Skills::default());
        run(&mut app, 12.0);
        let slow = count(&app, who, "coal");
        assert!(slow > 0 && slow < quick, "{slow} to {quick}");
    }

    #[test]
    fn a_full_bag_leaves_the_rest_at_the_feet() {
        let mut app = app();
        let (who, _) = mine(&mut app, "coal-vein", &["pickaxe"]);
        let defs = ItemDefs::read();
        let mut bag = app.world_mut().get_mut::<Bag>(who).unwrap();
        while stow(&mut bag, Item::new("pickaxe"), &defs).is_ok() {}
        while stow(&mut bag, Item::many("stone", 32), &defs).is_ok() {}
        run(&mut app, 8.0);
        assert!(app.world().get::<Mining>(who).is_none());
        assert_eq!(count(&app, who, "coal"), 0);
        let taken = app.world().resource::<Veins>().0[&key(1)].0;
        assert!(taken > 0, "it lies on the ground");
    }
}
