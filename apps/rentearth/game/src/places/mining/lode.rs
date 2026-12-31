//! Where ore lies: outcrops laid on a planet's land by its seed, the same
//! each time, as mapdb's veins say what lies where and professiondb's actions
//! what mining one takes and pays.

use std::sync::OnceLock;

use bevy::math::{DVec3, I64Vec3};
use bevy::prelude::*;
use bevy_skills::{Practice, XpCurve};
use kbve_proto::kbve::common::v1::extension::Value;
use kbve_proto::kbve::map::v1::WorldObjectDef;
use kbve_proto::kbve::profession::v1::{CurveKind, Profession};

use crate::world::planet::Globe;
use crate::world::terrain::{EDGE, SEA, biome_at, height_at, normal_at};

pub const PROFESSION: &str = "mining";
/// Metres between the places an outcrop may lie.
const SPACING: f64 = 90.0;
/// Metres across a field of one ore.
const FIELD: f64 = 1_300.0;
/// How thick an ore lies out of its fields, and how much thicker in them.
const THIN: f32 = 0.1;
const THICK: f32 = 1.8;
/// How thick every ore lies in a rich crater, as the thick of a field has it.
const STRUCK: f32 = 0.42;
/// The least rise of the ground's normal an outcrop stands on.
const FLAT: f32 = 0.75;
/// At home, how much of the ground is bare rock where one lies, and metres
/// from the island within which none does.
const BARE: f32 = 0.2;
const CLEAR: f64 = EDGE as f64 * 2.0;

/// A kind of vein.
#[derive(Clone, Debug)]
pub struct Kind {
    pub r#ref: String,
    /// The ore it yields, and what else a go may turn up, by chance.
    pub ore: String,
    pub extras: Vec<(String, u32, f32)>,
    /// Ore a go yields, what the vein holds, and seconds a go takes.
    pub yields: u32,
    pub holds: u32,
    pub secs: f32,
    pub practice: Practice,
    pub xp: u32,
    pub tools: Vec<String>,
    /// Seconds after it was last worked that it is whole again, and how much
    /// that varies one from another.
    pub renews: u32,
    pub varies: u32,
    /// Its ore's colours, how it glows, and whether it is crystals.
    pub colours: [LinearRgba; 2],
    pub glow: f32,
    pub crystal: bool,
    /// How thick it lies on home and on the others, and metres up it starts.
    shares: [f32; 2],
    over: f32,
}

/// Every kind of vein, and the trade of mining them.
#[derive(Debug)]
pub struct Kinds {
    pub all: Vec<Kind>,
    pub curve: XpCurve,
    /// The level a hired hand works at.
    pub hired: u32,
}

impl Kinds {
    pub fn get() -> &'static Self {
        static KINDS: OnceLock<Kinds> = OnceLock::new();
        KINDS.get_or_init(Self::read)
    }

    /// mapdb's resource nodes that name this game and a mining action.
    fn read() -> Self {
        let mining = crate::base::rows::professions()
            .professions
            .iter()
            .find(|p| p.r#ref == PROFESSION);
        let all = crate::base::rows::maps()
            .object_defs
            .iter()
            .filter(|row| row.tags.iter().any(|tag| tag == crate::GAME))
            .filter_map(|row| kind(row, mining?))
            .collect();
        let curve = mining
            .and_then(|p| p.experience_curve.as_ref())
            .filter(|c| c.kind == CurveKind::Polynomial as i32)
            .map_or_else(XpCurve::default, |c| XpCurve::Polynomial {
                base_xp: u64::from(c.base_xp),
                growth_factor: f64::from(c.growth_factor.unwrap_or(1.5)),
                max_level: c.max_level,
            });
        Self {
            all,
            curve,
            hired: mining.and_then(|p| p.trade_level).unwrap_or(0),
        }
    }
}

fn kind(row: &WorldObjectDef, mining: &Profession) -> Option<Kind> {
    let wanted = row.profession_action_ref.as_deref()?;
    let action = mining.actions.iter().find(|a| a.r#ref == wanted)?;
    let (ore, extras) = action.outputs.split_first()?;
    let said = |key: &str| {
        row.extensions
            .iter()
            .find(|e| e.key == key)
            .and_then(|e| e.value.as_ref())
    };
    let number = |key: &str| match said(key) {
        Some(Value::FloatValue(v)) => *v as f32,
        Some(Value::IntValue(v)) => *v as f32,
        _ => 0.0,
    };
    let colour = |key: &str| match said(key) {
        Some(Value::StringValue(hex)) => Srgba::hex(hex).ok().map(LinearRgba::from),
        _ => None,
    };
    let weight = row.spawn_weight.unwrap_or(0.0);
    Some(Kind {
        r#ref: row.r#ref.clone(),
        ore: ore.item_ref.clone(),
        extras: extras
            .iter()
            .map(|e| {
                (
                    e.item_ref.clone(),
                    e.quantity.max(1),
                    e.chance.unwrap_or(1.0),
                )
            })
            .collect(),
        yields: row.harvest_yield.unwrap_or(1).max(1) as u32,
        holds: row.max_amount.unwrap_or(1).max(1) as u32,
        secs: row.harvest_time_ms.unwrap_or(4000).max(500) as f32 / 1000.0,
        practice: Practice {
            required: action.required_level,
            outgrown: action.outgrown_level,
            haste: action.haste_per_level.unwrap_or(0.0),
            spare: action.spare_per_level.unwrap_or(0.0),
            care: action.care_per_level.unwrap_or(0.0),
        },
        xp: action.xp_reward,
        tools: action.tool_refs.clone(),
        renews: row.respawn_time_secs.unwrap_or(3600).max(1) as u32,
        varies: row.respawn_variance.unwrap_or(0).max(0) as u32,
        colours: [colour("ore_colour")?, colour("fleck_colour")?],
        glow: number("glow"),
        crystal: matches!(said("habit"), Some(Value::StringValue(habit)) if habit == "crystal"),
        shares: [
            number("home_share") * weight,
            number("ochre_share") * weight,
        ],
        over: number("over_metres"),
    })
}

/// A place an outcrop lies: its land's seed, and its cell of the lattice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub seed: u32,
    pub cell: I64Vec3,
}

impl Key {
    /// Nought to one, the same each time for the same `salt`.
    pub fn roll(&self, salt: u32) -> f32 {
        hash(self.cell, self.seed, salt) as f32
    }
}

/// An outcrop as it is laid.
#[derive(Clone, Copy, Debug)]
pub struct Outcrop {
    pub key: Key,
    /// Which of [`Kinds`].
    pub kind: usize,
    /// Where its foot is, from home's middle in home's axes, and the way its
    /// ground faces along them.
    pub at: DVec3,
    pub up: DVec3,
}

/// The outcrops within `reach` metres of `about`, a place from the planet's
/// middle.
pub fn lodes(globe: &Globe, about: DVec3, reach: f64) -> Vec<Outcrop> {
    let radius = globe.planet.radius;
    let Some(about) = about.try_normalize().map(|way| way * radius) else {
        return Vec::new();
    };
    let kinds = &Kinds::get().all;
    let seed = globe.land.seed;
    let low = ((about - reach) / SPACING).floor().as_i64vec3();
    let high = ((about + reach) / SPACING).ceil().as_i64vec3();
    let mut out = Vec::new();
    for x in low.x..=high.x {
        for y in low.y..=high.y {
            for z in low.z..=high.z {
                let key = Key {
                    seed,
                    cell: I64Vec3::new(x, y, z),
                };
                let Some(way) = way(key, radius) else {
                    continue;
                };
                let near = (way * radius).distance_squared(about) <= reach * reach;
                let Some(kind) = near.then(|| lies(kinds, globe, key, way)).flatten() else {
                    continue;
                };
                out.extend(stood(globe, key, kind, way));
            }
        }
    }
    out
}

/// The way out to a lattice cell's one place, if that is the planet's ground:
/// a place is strewn in each cell, and those in the shell one cell thick about
/// the planet are its own, as thick at its poles as anywhere.
fn way(key: Key, radius: f64) -> Option<DVec3> {
    let cell = key.cell.as_dvec3();
    let middle = ((cell + 0.5) * SPACING).length() - radius;
    if middle.abs() > SPACING * 1.5 {
        return None;
    }
    let jitter = DVec3::new(
        hash(key.cell, key.seed, 11),
        hash(key.cell, key.seed, 12),
        hash(key.cell, key.seed, 13),
    );
    let at = (cell + jitter) * SPACING;
    ((at.length() - radius).abs() < SPACING * 0.5).then(|| at.normalize())
}

/// What kind lies there, if any does: each as likely as its row has it on
/// that planet, and likelier in its own fields.
fn lies(kinds: &[Kind], globe: &Globe, key: Key, way: DVec3) -> Option<usize> {
    let body = globe.body.min(1);
    let mut roll = key.roll(14);
    let struck = match globe.land.rich(way * globe.planet.radius) {
        Some(_) => STRUCK,
        None => 0.0,
    };
    for (n, kind) in kinds.iter().enumerate() {
        let share = kind.shares[body];
        if share <= 0.0 {
            continue;
        }
        let at = way * globe.planet.radius / FIELD;
        let rich = noise(at, globe.land.seed ^ key_of(&kind.r#ref));
        let rich = smoothstep(0.6, 0.8, rich).max(struck);
        roll -= share * (THIN + THICK * rich);
        if roll < 0.0 {
            return Some(n);
        }
    }
    None
}

/// It stood on the ground there, if the ground will have it.
fn stood(globe: &Globe, key: Key, kind: usize, way: DVec3) -> Option<Outcrop> {
    let flat = globe.back_ground(globe.centre + way * globe.planet.radius)?;
    let on = globe.plane(flat);
    let y = height_at(globe, on);
    let over = Kinds::get().all[kind].over;
    if y < SEA + 2.0 && globe.land.sea || over > 0.0 && y < over {
        return None;
    }
    let normal = normal_at(globe, on);
    if normal.y < FLAT {
        return None;
    }
    if globe.land.island {
        let home = globe.from_home(way.to_array());
        if home.is_some_and(|home| home.length() < CLEAR) {
            return None;
        }
        let [_, _, _, rock, ..] = biome_at(globe, on, y, normal.y, -40.0);
        if rock < BARE {
            return None;
        }
    }
    Some(Outcrop {
        key,
        kind,
        at: globe.out_ground(Vec3::new(flat.x, y, flat.z)),
        up: globe.planetward_ground(normal),
    })
}

/// A number a name is told apart by.
fn key_of(name: &str) -> u32 {
    name.bytes().fold(0x811c_9dc5, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    })
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn hash(cell: I64Vec3, seed: u32, salt: u32) -> f64 {
    let mut h = (cell.x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (cell.y as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f)
        ^ (cell.z as u64).wrapping_mul(0x1656_67b1_9e37_79f9)
        ^ (u64::from(seed) << 32 | u64::from(salt)).wrapping_mul(0xd6e8_feb8_6659_fd93);
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// Value noise, nought to one.
fn noise(p: DVec3, seed: u32) -> f32 {
    let cell = p.floor();
    let f = p - cell;
    let s = f * f * (3.0 - 2.0 * f);
    let cell = cell.as_i64vec3();
    let at = |x, y, z| hash(cell + I64Vec3::new(x, y, z), seed, 0);
    let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let face = |z| {
        lerp(
            lerp(at(0, 0, z), at(1, 0, z), s.x),
            lerp(at(0, 1, z), at(1, 1, z), s.x),
            s.y,
        )
    };
    lerp(face(0), face(1), s.z) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::space::{ochre_at, ochre_radius};
    use crate::world::terrain::land::OCHRE;

    pub(crate) fn ochre() -> Globe {
        let over = ochre_at() - ochre_at().normalize() * (ochre_radius() + 18_000.0);
        Globe::starter().landing(1, ochre_at(), ochre_radius(), OCHRE, over)
    }

    fn about(globe: &Globe, at: Vec3) -> DVec3 {
        globe.out(at) - globe.centre
    }

    #[test]
    fn the_rows_have_veins_to_mine_and_their_ore_is_kept_not_used_up() {
        let kinds = &Kinds::get().all;
        let items = crate::base::rows::items();
        for wanted in [
            "coal",
            "copper-ore",
            "iron-ore",
            "cobalt-ore",
            "adamantine-ore",
        ] {
            let kind = kinds.iter().find(|k| k.ore == wanted);
            let kind = kind.unwrap_or_else(|| panic!("no vein of {wanted}"));
            assert!(
                kind.holds >= kind.yields && kind.shares[1] > 0.0,
                "{wanted}"
            );
            assert!(kind.tools.iter().any(|tool| tool == "pickaxe"), "{wanted}");
            let item = items.items.iter().find(|item| item.r#ref == wanted);
            let item = item.unwrap_or_else(|| panic!("no item {wanted}"));
            assert_ne!(item.consumable, Some(true), "{wanted}");
            for (extra, ..) in &kind.extras {
                assert!(items.items.iter().any(|i| i.r#ref == *extra), "{extra}");
            }
        }
        assert!(
            kinds.iter().any(|k| k.practice.required == 0),
            "something for a new hand"
        );
        assert!(Kinds::get().hired > 0);
    }

    #[test]
    fn ochre_has_ore_within_a_walk_wherever_one_lands() {
        let globe = ochre();
        let mut kinds = std::collections::HashSet::new();
        for n in 0..12 {
            let a = n as f32 * 0.9;
            let at = Vec3::new(a.cos(), 0.0, a.sin()) * (n as f32 * 1_500.0);
            let found = lodes(&globe, about(&globe, at), 900.0);
            kinds.extend(found.iter().map(|o| o.kind));
            assert!(found.len() < 220, "{} about {at}", found.len());
        }
        let near = lodes(&globe, about(&globe, Vec3::ZERO), 5_000.0);
        assert!(near.len() > 100, "{} within five kilometres", near.len());
        assert!(kinds.len() >= 3, "kinds {kinds:?}");
    }

    #[test]
    fn a_rich_crater_has_ore_thick_on_its_floor() {
        let globe = ochre();
        let crater = globe
            .land
            .rich_about(about(&globe, Vec3::ZERO))
            .expect("one by where a ship comes down");
        let found = lodes(&globe, crater.middle, 900.0);
        let kinds: std::collections::HashSet<_> = found.iter().map(|o| o.kind).collect();
        assert!((60..220).contains(&found.len()), "{}", found.len());
        assert!(kinds.len() >= 3, "{kinds:?}");
    }

    #[test]
    fn home_has_little_and_none_by_the_island() {
        let globe = Globe::starter();
        let home = lodes(
            &globe,
            about(&globe, Vec3::new(-9_000.0, 0.0, 0.0)),
            5_000.0,
        );
        let ochre = ochre();
        let there = lodes(&ochre, about(&ochre, Vec3::ZERO), 5_000.0);
        assert!(
            home.len() * 5 < there.len(),
            "{} to {}",
            home.len(),
            there.len()
        );
        for outcrop in &home {
            let at = globe.back(outcrop.at).unwrap();
            assert!(at.y > SEA && at.xz().length() > CLEAR as f32);
        }
    }

    #[test]
    fn an_outcrop_lies_where_it_lay_however_the_ship_came_down() {
        let one = ochre();
        let other = one.shifted(Vec2::new(700.0, -300.0)).laid_under(Vec3::ZERO);
        assert!(!one.same_plane(&other));
        let middle = about(&other, Vec3::ZERO);
        let (a, b) = (lodes(&one, middle, 1_500.0), lodes(&other, middle, 1_500.0));
        assert!(a.len() > 5, "{}", a.len());
        let kept = a.iter().filter(|a| {
            b.iter()
                .any(|b| b.key == a.key && b.kind == a.kind && b.at.distance(a.at) < 0.5)
        });
        assert!(kept.count() + 2 >= a.len(), "{} of {}", b.len(), a.len());
    }

    #[test]
    fn each_stands_on_its_ground() {
        let globe = ochre();
        for outcrop in lodes(&globe, about(&globe, Vec3::ZERO), 900.0) {
            let at = globe.back(outcrop.at).unwrap();
            let ground = height_at(&globe, globe.plane(at));
            assert!((at.y - ground).abs() < 0.2, "{} over {ground}", at.y);
            let over = Kinds::get().all[outcrop.kind].over;
            assert!(over == 0.0 || at.y >= over - 0.2);
        }
    }
}
