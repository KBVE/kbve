//! Blood shed where a body is hurt, as this client alone paints it: the server
//! keeps what a body has left, and every client watching it fall spills its
//! own. Laid in a field round the player that the lawn and the streets read
//! where they are drawn, as they read the built shade.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::tasks::{block_on, poll_once};
use rareicon_world::status::Blood;
use rareicon_world::structures::Storey;

use crate::GameSet;
use crate::actor::ailment::{Afflicted, Condition};
use crate::actor::vitals::{Dead, Health, Inanimate};
use crate::world::chunk::TILE_SIZE;
use crate::world::ripple::Splash;
use crate::world::water::{Dye, PLUME_GONE, PLUMES, Plume, dyed};

pub struct BloodPlugin;

impl Plugin for BloodPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Gore::asked())
            .add_message::<Splash>()
            .init_resource::<Stains>()
            .init_resource::<StainField>()
            .add_systems(Startup, compile)
            .add_systems(
                Update,
                (spill, pool, close, trail, lay, stir)
                    .chain()
                    .in_set(GameSet::Present)
                    .run_if(|gore: Res<Gore>| gore.0),
            );
    }
}

/// Whether blood is drawn at all: the page's Gore pick or the Options one,
/// kept as `gore` (`rareicon:gore` in the page's store).
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gore(pub bool);

impl Gore {
    fn asked() -> Gore {
        Gore(crate::settings::asked("gore").as_deref() != Some("off"))
    }
}

/// What a body bleeds, where it is not red: a slime's ichor, or nothing at all
/// for a minion. Off its row; see `rareicon_world::sheet::NpcId::blood`.
#[derive(Component, Clone, Copy, Debug)]
pub struct Veins(pub Option<Blood>);

/// The cuts still open on a body. Each wound opens one; health coming back
/// closes them, so a body healed whole is clean again.
#[derive(Component, Debug)]
struct Wounds {
    open: u8,
    blood: Blood,
    last: f32,
    /// When it next leaves a thread of blood in the water, if it is in it.
    trails: f32,
    /// In the water since its last cut: what was on it is washed off, and the
    /// cuts show as old ones.
    washed: bool,
}

/// The cuts on a body's cards, packed for `iso/face.wesl`: how many in the
/// low four bits, which blood in the next two, how dried in the next two, the
/// body's own seed in the twelve above, so they fall in the same places every
/// frame, and the top twelve left for [`Anchored`].
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bloodied(pub u32);

impl Bloodied {
    fn packed(open: u8, blood: Blood, dried: u32, who: Entity) -> Bloodied {
        let kind = match blood {
            Blood::Red => 0,
            Blood::Ichor => 1,
            Blood::Black => 2,
        };
        let seed = (unit(who.to_bits() as u32) * (1u32 << 12) as f32) as u32;
        Bloodied(u32::from(open.min(15)) | kind << 4 | dried.min(3) << 6 | seed << 8)
    }

    pub fn tag(self, anchored: Option<&Anchored>) -> u32 {
        anchored.map_or(self.0, |anchored| anchored.on(self.0))
    }
}

/// This frame's chest on a body that moves about its cells, whose cuts would
/// else stay put: pixels off the cell's middle, and the row under its neck.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Anchored {
    pub across: i8,
    pub chest: u8,
}

impl Anchored {
    /// In `tag`'s top twelve bits: one saying it is anchored, five signed for
    /// across, six for the chest's row.
    pub fn on(self, tag: u32) -> u32 {
        let across = (i32::from(self.across).clamp(-16, 15) & 31) as u32;
        let chest = u32::from(self.chest.min(63));
        tag & 0x000f_ffff | 1 << 20 | across << 21 | chest << 26
    }
}

/// The most cuts a body shows, and seconds a cut takes over each of its three
/// steps of drying.
const CUTS: u8 = 8;
const CUT_DRIES: f32 = 20.0;

/// The health a body was last seen with. A fall in it is a wound, however it
/// came: a blow here, or the server's copy arriving lower.
#[derive(Component, Debug)]
struct Felt {
    was: u32,
    since: f32,
}

/// The first moments a body is watched it is still being told its health: a
/// body the server sent comes up full off its row and is mirrored down.
const SETTLING: f32 = 1.0;

/// Texels a tile across, and tiles from the player either way.
const PER_TILE: u32 = 4;
const REACH: i32 = 20;
/// Tiles the player may go from the field's middle before it is laid round
/// them again.
const DRIFT: f32 = 6.0;

/// Storeys a field is laid for, the ground's first: one layer each, as many
/// as the highest anything was spilled on.
const STOREYS: u8 = 4;

/// Seconds either side of a poison's own tick a fall in health is put down
/// to the venom.
const VENOM_WINDOW: f32 = 0.75;

/// The most kept; the oldest go first.
const MOST: usize = 600;

/// Seconds wet, then drying, then fading, then gone.
const WET: f32 = 15.0;
const DRY: f32 = 60.0;
const FADES: f32 = 150.0;
const GONE: f32 = 240.0;

/// Seconds a fresh spill is let gather before the field is laid again, and
/// between layings while all it does is age.
const FRESH_EVERY: f32 = 0.08;
const AGE_EVERY: f32 = 2.0;

/// A corpse's pool: tiles across at the most, and seconds to spread to it.
const POOL: f32 = 0.9;
const SPREADS: f32 = 6.0;

#[derive(Clone, Copy, Debug)]
struct Splat {
    /// World tiles.
    at: Vec2,
    radius: f32,
    born: f32,
    /// Seconds to grow to `radius`; nought for at once.
    spreads: f32,
    blood: Blood,
    /// The shift of this one off its blood's colour, minus one to one.
    shift: f32,
    storey: u8,
}

#[derive(Resource, Default)]
pub struct Stains {
    splats: Vec<Splat>,
    /// What fell in the water, and when on this clock.
    plumes: Vec<(f32, Plume)>,
    stirred: bool,
    middle: Option<Vec2>,
    laid_at: f32,
    fresh: bool,
    /// The field being laid on a worker, applied once it is back.
    laying: Option<bevy_tasker::SpawnedTask<Laid>>,
}

/// The field and how it is read: its south-west corner in tiles, texels a
/// tile, texels a side, a storey's layer laid above the one below it; a side
/// of nought for no blood anywhere, which the ground reads nothing of. Apart
/// from [`Stains`], which moves every frame a field is being laid, so what
/// reads this is told only when it changes.
#[derive(Resource, Default)]
pub struct StainField {
    pub field: Option<Handle<Image>>,
    pub view: Vec4,
}

/// A field laid off the frame.
struct Laid {
    pixels: Vec<u8>,
    side: usize,
    storeys: usize,
    origin: Vec2,
}

fn spill(
    time: Res<Time>,
    clock: Res<crate::world::clock::Clock>,
    mut commands: Commands,
    mut stains: ResMut<Stains>,
    mut splashes: MessageWriter<Splash>,
    mut bodies: Query<
        (
            Entity,
            &Health,
            &GlobalTransform,
            Option<&mut Felt>,
            Option<&Veins>,
            Option<&Afflicted>,
            Option<&Storey>,
            Option<&mut Wounds>,
        ),
        // Asked only of a body whose health moved, which a new one's has.
        (Without<Inanimate>, Without<Dead>, Changed<Health>),
    >,
) {
    let now = time.elapsed_secs();
    for (who, health, at, felt, veins, afflicted, storey, wounds) in &mut bodies {
        let Some(mut felt) = felt else {
            commands.entity(who).insert(Felt {
                was: health.now(),
                since: now,
            });
            continue;
        };
        let was = std::mem::replace(&mut felt.was, health.now());
        let taken = was.saturating_sub(health.now());
        if taken == 0 || now - felt.since < SETTLING {
            continue;
        }
        let venom = afflicted
            .filter(|on| on.ticking(Condition::Venom, clock.0, VENOM_WINDOW))
            .and_then(|on| on.course(Condition::Venom))
            .map_or(0, |venom| {
                u32::from(venom.level) * crate::actor::stats::SCALE
            });
        let wound = taken.saturating_sub(venom);
        let Some(blood) = veins.map_or(Some(Blood::Red), |veins| veins.0) else {
            continue;
        };
        if wound == 0 {
            continue;
        }
        opened(&mut commands, who, wounds, blood, 1, now);
        let Some(storey) = layer(storey) else {
            continue;
        };
        let share = wound as f32 / health.most().max(1) as f32;
        let seed = who.to_bits() as u32 ^ (now * 1000.0) as u32;
        stains.wounded(tiles(at), storey, share, blood, seed, now);
        // A blow landed in the water breaks its surface.
        if storey == 0 && in_water(tiles(at)) {
            splashes.write(Splash {
                at: at.translation().truncate(),
                force: (SPLASH_LEAST + share * 3.0).min(1.0),
            });
        }
    }
}

/// A body falls into a pool of what it bleeds.
fn pool(
    time: Res<Time>,
    mut commands: Commands,
    mut stains: ResMut<Stains>,
    mut fallen: Query<
        (
            Entity,
            &GlobalTransform,
            Option<&Veins>,
            Option<&Storey>,
            Option<&mut Wounds>,
        ),
        Added<Dead>,
    >,
) {
    let now = time.elapsed_secs();
    for (who, at, veins, storey, wounds) in &mut fallen {
        let Some(blood) = veins.map_or(Some(Blood::Red), |veins| veins.0) else {
            continue;
        };
        // The killing blow lands with the death, and spill keeps off the dead.
        opened(&mut commands, who, wounds, blood, 2, now);
        let Some(storey) = layer(storey) else {
            continue;
        };
        stains.add(Splat {
            at: tiles(at) + Vec2::new(0.1, -0.15),
            radius: POOL,
            born: now,
            spreads: SPREADS,
            blood,
            shift: unit(who.to_bits() as u32) * 2.0 - 1.0,
            storey,
        });
    }
}

fn opened(
    commands: &mut Commands,
    who: Entity,
    wounds: Option<Mut<Wounds>>,
    blood: Blood,
    cuts: u8,
    now: f32,
) {
    match wounds {
        Some(mut wounds) => {
            wounds.open = (wounds.open + cuts).min(CUTS);
            wounds.blood = blood;
            wounds.last = now;
            wounds.washed = false;
        }
        None => {
            commands.entity(who).insert(Wounds {
                open: cuts.min(CUTS),
                blood,
                last: now,
                trails: now + TRAILS_EVERY,
                washed: false,
            });
        }
    }
}

/// As many cuts stay open as the health still missing would make, all of
/// them on the dead; a body made whole is let go of.
fn close(
    time: Res<Time>,
    mut commands: Commands,
    mut bodies: Query<(Entity, &mut Wounds, &Health, Option<&Bloodied>, Has<Dead>)>,
) {
    let now = time.elapsed_secs();
    for (who, mut wounds, health, drawn, dead) in &mut bodies {
        let missing = 1.0 - health.now() as f32 / health.most().max(1) as f32;
        let most = match dead {
            true => CUTS,
            false => (missing * f32::from(CUTS)).ceil() as u8,
        };
        if wounds.open > most {
            wounds.open = most;
        }
        if wounds.open == 0 {
            commands.entity(who).remove::<(Wounds, Bloodied)>();
            continue;
        }
        let dried = match wounds.washed {
            true => 3,
            false => ((now - wounds.last) / CUT_DRIES) as u32,
        };
        let tag = Bloodied::packed(wounds.open, wounds.blood, dried, who);
        if drawn != Some(&tag) {
            commands.entity(who).insert(tag);
        }
    }
}

/// The field's layer for a body on `storey`, none aboard a ship or above the
/// highest laid; a body with no storey of its own is on the ground.
fn layer(storey: Option<&Storey>) -> Option<u8> {
    match storey.copied().unwrap_or(Storey::GROUND) {
        Storey::ABOARD => None,
        Storey(storey) => (storey < STOREYS).then_some(storey),
    }
}

fn tiles(at: &GlobalTransform) -> Vec2 {
    at.translation().truncate() / TILE_SIZE as f32
}

impl Stains {
    /// A wound worth `share` of a body's health: a splash at its feet and
    /// drops thrown round it, more and further the harder the blow.
    pub(crate) fn wounded(
        &mut self,
        at: Vec2,
        storey: u8,
        share: f32,
        blood: Blood,
        seed: u32,
        now: f32,
    ) {
        let hard = (share * 6.0).clamp(0.15, 1.0);
        let mut roll = Roll(seed | 1);
        self.add(Splat {
            at: at + Vec2::new(roll.signed(), roll.signed()) * 0.1,
            radius: 0.18 + 0.22 * hard,
            born: now,
            spreads: 0.0,
            blood,
            shift: roll.signed(),
            storey,
        });
        let thrown = Vec2::from_angle(roll.next() * std::f32::consts::TAU);
        for _ in 0..(2.0 + 8.0 * hard) as usize {
            let off = Vec2::from_angle(roll.signed() * 1.2).rotate(thrown);
            self.add(Splat {
                at: at + off * (0.2 + roll.next() * (0.4 + 0.8 * hard)),
                radius: 0.05 + roll.next() * 0.1,
                born: now,
                spreads: 0.0,
                blood,
                shift: roll.signed(),
                storey,
            });
        }
    }

    fn add(&mut self, splat: Splat) {
        if splat.storey == 0 && in_water(splat.at) {
            if self.plumes.len() >= PLUMES {
                self.plumes.remove(0);
            }
            self.plumes.push((splat.born, plumed(&splat)));
            self.stirred = true;
            return;
        }
        if self.splats.len() >= MOST {
            self.splats.remove(0);
        }
        self.splats.push(splat);
        self.fresh = true;
    }

    /// Whether nothing a blow at `at`, in tiles, could have thrown is still
    /// to be seen there.
    pub(crate) fn faded_at(&self, at: Vec2, now: f32) -> bool {
        !self
            .splats
            .iter()
            .any(|splat| now - splat.born < GONE && splat.at.distance(at) < THROWN)
    }
}

/// Tiles from a wound the hardest blow throws its drops.
const THROWN: f32 = 2.0;

/// Where the field is laid round in the player's place, in world tiles: the
/// museum's splash, far from the body waiting at its spawn.
#[derive(Component, Clone, Copy, Debug)]
pub struct LaidRound(pub Vec2);

/// Whether a splat at `at`, in tiles, falls in a pond rather than on its bed:
/// in it as a wader is, so not on a bridge's deck over it.
fn in_water(at: Vec2) -> bool {
    let world = at * TILE_SIZE as f32;
    crate::museum::floor().is_none()
        && crate::world::water::wet_at(world)
        && !rareicon_world::bridge::on_deck(world)
}

/// What a splat makes of the water: the same blood, wet, spread wider and
/// thinner than it would lie on the ground, a pool's the most of all.
fn plumed(splat: &Splat) -> Plume {
    let (colour, ..) = drawn(splat, 0.0);
    Plume {
        at: splat.at * TILE_SIZE as f32,
        born: splat.born.rem_euclid(SHADER_CLOCK),
        strength: match splat.spreads > 0.0 {
            true => 1.6,
            false => 0.5 + splat.radius,
        },
        colour,
        radius: splat.radius * TILE_SIZE as f32,
    }
}

/// When the shader's clock turns over: bevy's wrap period.
const SHADER_CLOCK: f32 = 3600.0;

/// Drops what has thinned out of the water and writes what is left, only
/// when that changes: the plumes move in the shader on their own.
fn stir(
    time: Res<Time>,
    mut stains: ResMut<Stains>,
    dye: Res<Dye>,
    mut images: ResMut<Assets<Image>>,
) {
    let now = time.elapsed_secs();
    let before = stains.plumes.len();
    stains.plumes.retain(|(born, _)| now - born < PLUME_GONE);
    if !stains.stirred && stains.plumes.len() == before {
        return;
    }
    stains.stirred = false;
    let plumes: Vec<Plume> = stains.plumes.iter().map(|(_, plume)| *plume).collect();
    if let Some(mut image) = images.get_mut(&dye.0) {
        image.data = Some(dyed(&plumes));
    }
}

/// A wounded body in the water bleeds into it as it goes, a thread a little
/// over every second, more for more open cuts; and what was on it washes off.
fn trail(
    time: Res<Time>,
    mut stains: ResMut<Stains>,
    mut bodies: Query<(Entity, &GlobalTransform, Option<&Storey>, &mut Wounds), Without<Dead>>,
) {
    let now = time.elapsed_secs();
    for (who, at, storey, mut wounds) in &mut bodies {
        if now < wounds.trails || wounds.open == 0 {
            continue;
        }
        wounds.trails = now + TRAILS_EVERY;
        if layer(storey) != Some(0) || !in_water(tiles(at)) {
            continue;
        }
        let mut roll = Roll(who.to_bits() as u32 ^ (now * 1000.0) as u32);
        stains.add(Splat {
            at: tiles(at) + Vec2::new(roll.signed(), roll.signed()) * 0.2,
            radius: 0.05 + 0.02 * f32::from(wounds.open),
            born: now,
            spreads: 0.0,
            blood: wounds.blood,
            shift: roll.signed(),
            storey: 0,
        });
        if !wounds.washed {
            wounds.washed = true;
        }
    }
}

/// Seconds between the threads a wounded body leaves in the water.
const TRAILS_EVERY: f32 = 1.2;

/// How hard the lightest blow breaks the water, a body falling in being one.
const SPLASH_LEAST: f32 = 0.35;

/// A splat's colour, its strength, and how far it has spread, `age` seconds
/// in, premultiplied.
fn drawn(splat: &Splat, age: f32) -> (Vec3, f32, f32) {
    let (wet, dry) = match splat.blood {
        Blood::Red => (Vec3::new(0.30, 0.004, 0.008), Vec3::new(0.09, 0.012, 0.006)),
        Blood::Ichor => (Vec3::new(0.10, 0.28, 0.012), Vec3::new(0.035, 0.07, 0.008)),
        Blood::Black => (
            Vec3::new(0.07, 0.004, 0.035),
            Vec3::new(0.025, 0.004, 0.012),
        ),
    };
    let drying = ((age - WET) / (DRY - WET)).clamp(0.0, 1.0);
    let shifted = Vec3::new(1.0 + 0.25 * splat.shift, 1.0 - 0.3 * splat.shift, 1.0);
    let colour = wet.lerp(dry, drying) * shifted;
    let strength = 1.0 - ((age - FADES) / (GONE - FADES)).clamp(0.0, 1.0);
    let spread = match splat.spreads > 0.0 {
        true => (age / splat.spreads).clamp(0.0, 1.0).sqrt(),
        false => 1.0,
    };
    (colour, strength, spread)
}

/// RGBA, premultiplied: the colour of what lies on each texel and how much of
/// it, the stronger of two that overlap taking more of the colour.
fn laid(splats: &[Splat], origin: Vec2, side: usize, storeys: usize, now: f32) -> Vec<u8> {
    let per = PER_TILE as f32;
    let mut colour = vec![Vec3::ZERO; side * side * storeys];
    let mut cover = vec![0.0f32; side * side * storeys];
    for splat in splats {
        let (rgb, strength, spread) = drawn(splat, now - splat.born);
        let radius = splat.radius * spread;
        if strength <= 0.0 || radius <= 0.0 || usize::from(splat.storey) >= storeys {
            continue;
        }
        let above = usize::from(splat.storey) * side * side;
        let middle = (splat.at - origin) * per;
        let reach = radius * per + 1.0;
        let low = (middle - reach).floor().max(Vec2::ZERO);
        let high = (middle + reach).ceil().min(Vec2::splat(side as f32 - 1.0));
        if low.x > high.x || low.y > high.y {
            continue;
        }
        for y in low.y as usize..=high.y as usize {
            for x in low.x as usize..=high.x as usize {
                let d =
                    (Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - middle).length() / (radius * per);
                let c = (1.0 - d * d).max(0.0) * strength;
                if c <= 0.0 {
                    continue;
                }
                let texel = above + y * side + x;
                let over = cover[texel] + c;
                colour[texel] = (colour[texel] * cover[texel] + rgb * c) / over;
                cover[texel] = over.min(1.0);
            }
        }
    }
    colour
        .iter()
        .zip(&cover)
        .flat_map(|(rgb, a)| {
            let rgb = *rgb * *a;
            [rgb.x, rgb.y, rgb.z, *a].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
        })
        .collect()
}

/// Laid on a worker from a copy of the splats, and put up when it is back:
/// a field is every splat over every texel round the player, and on the
/// frame a fight's worth of fresh blood was laid a dozen times a second.
fn lay(
    time: Res<Time>,
    mut stains: ResMut<Stains>,
    mut shown: ResMut<StainField>,
    mut images: ResMut<Assets<Image>>,
    player: Query<&GlobalTransform, With<crate::actor::player::Player>>,
    round: Query<&LaidRound>,
) {
    if let Some(task) = stains.laying.as_mut() {
        let Some(laid) = block_on(poll_once(task)) else {
            return;
        };
        stains.laying = None;
        let size = Extent3d {
            width: laid.side as u32,
            height: (laid.side * laid.storeys) as u32,
            depth_or_array_layers: 1,
        };
        let view = Vec4::new(
            laid.origin.x,
            laid.origin.y,
            PER_TILE as f32,
            laid.side as f32,
        );
        if shown.view != view {
            shown.view = view;
        }
        // Written into the field already up when it is the same size, so
        // nothing that reads it is touched: a new field is every lawn's
        // material made again.
        let kept = shown.field.clone().filter(|field| {
            images
                .get(field)
                .is_some_and(|image| image.texture_descriptor.size == size)
        });
        if let Some(mut image) = kept.and_then(|field| images.get_mut(&field)) {
            image.data = Some(laid.pixels);
        } else {
            let image = Image::new(
                size,
                TextureDimension::D2,
                laid.pixels,
                TextureFormat::Rgba8Unorm,
                RenderAssetUsages::RENDER_WORLD,
            );
            shown.field = Some(images.add(image));
        }
    }
    let now = time.elapsed_secs();
    let here = match round.iter().next() {
        Some(round) => round.0,
        None => match player.single() {
            Ok(at) => tiles(at),
            Err(_) => return,
        },
    };
    let moved = stains
        .middle
        .is_none_or(|middle| (here - middle).abs().max_element() > DRIFT);
    let every = match stains.fresh {
        true => FRESH_EVERY,
        false => AGE_EVERY,
    };
    if !moved && (stains.splats.is_empty() || now - stains.laid_at < every) {
        return;
    }
    let middle = here.round();
    stains.splats.retain(|splat| now - splat.born < GONE);
    // Nothing left to lay: the ground is told so and reads no field at all,
    // and walking about lays nothing.
    if stains.splats.is_empty() {
        if shown.view.w != 0.0 {
            shown.view.w = 0.0;
        }
        stains.middle = Some(middle);
        stains.fresh = false;
        return;
    }
    let origin = middle - Vec2::splat(REACH as f32);
    let side = (2 * REACH) as usize * PER_TILE as usize;
    let storeys = stains
        .splats
        .iter()
        .map(|splat| usize::from(splat.storey) + 1)
        .max()
        .unwrap_or(1);
    let splats = stains.splats.clone();
    stains.laying = Some(bevy_tasker::spawn_quick(async move {
        Laid {
            pixels: laid(&splats, origin, side, storeys, now),
            side,
            storeys,
            origin,
        }
    }));
    stains.middle = Some(middle);
    stains.laid_at = now;
    stains.fresh = false;
}

/// A splitmix step: drops thrown the same way every time a body is struck the
/// same moment, and no generator held anywhere.
struct Roll(u32);

impl Roll {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9);
        unit(self.0)
    }

    fn signed(&mut self) -> f32 {
        self.next() * 2.0 - 1.0
    }
}

fn unit(seed: u32) -> f32 {
    let mut z = seed;
    z = (z ^ (z >> 16)).wrapping_mul(0x85eb_ca6b);
    z = (z ^ (z >> 13)).wrapping_mul(0xc2b2_ae35);
    z ^= z >> 16;
    (z >> 8) as f32 / (1u32 << 24) as f32
}

const SHADER: Handle<Shader> = uuid_handle!("5b7d2e91-3c4a-4f68-b0e2-9a17c6d84f23");

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        crate::iso::wesl(
            format!(
                "const TILE: f32 = {:?};\n{}",
                TILE_SIZE as f32,
                include_str!("blood.wesl"),
            ),
            "embedded://rareicon/blood.wesl",
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn splat(at: Vec2, born: f32) -> Splat {
        Splat {
            at,
            radius: 0.5,
            born,
            spreads: 0.0,
            blood: Blood::Red,
            shift: 0.0,
            storey: 0,
        }
    }

    fn cover(field: &[u8], side: usize, x: usize, y: usize) -> u8 {
        field[(y * side + x) * 4 + 3]
    }

    /// The middle of a pond near the spawn, and somewhere dry.
    fn wet_and_dry() -> (Vec2, Vec2) {
        let around = (-80..=80).flat_map(|y| (-80..=80).map(move |x| IVec2::new(x, y)));
        let wet = around
            .clone()
            .find(|tile| {
                (-2..=2).all(|y| {
                    (-2..=2).all(|x| crate::world::terrain::is_water(*tile + IVec2::new(x, y)))
                }) && !rareicon_world::bridge::on_deck((tile.as_vec2() + 0.5) * TILE_SIZE as f32)
            })
            .expect("no pond near the spawn");
        let dry = around
            .clone()
            .find(|tile| {
                (-2..=2).all(|y| {
                    (-2..=2).all(|x| !crate::world::terrain::is_water(*tile + IVec2::new(x, y)))
                })
            })
            .expect("nothing dry near the spawn");
        (wet.as_vec2() + 0.5, dry.as_vec2() + 0.5)
    }

    #[test]
    fn blood_in_a_pond_clouds_it_rather_than_staining_its_bed() {
        let (wet, dry) = wet_and_dry();
        let mut stains = Stains::default();
        stains.add(splat(wet, 0.0));
        assert_eq!(stains.plumes.len(), 1, "no plume");
        assert!(stains.splats.is_empty(), "stained the bed");
        assert_eq!(stains.plumes[0].1.at, wet * TILE_SIZE as f32);
        stains.add(splat(dry, 0.0));
        assert_eq!(stains.splats.len(), 1, "the bank kept nothing");
        assert_eq!(stains.plumes.len(), 1);
    }

    #[test]
    fn a_body_bleeding_in_a_pond_clouds_it_and_comes_out_washed() {
        let (wet, dry) = wet_and_dry();
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Stains>()
            .add_systems(Update, trail);
        let wounds = |at: Vec2| {
            (
                GlobalTransform::from_translation((at * TILE_SIZE as f32).extend(0.0)),
                Wounds {
                    open: 3,
                    blood: Blood::Red,
                    last: 0.0,
                    trails: 0.0,
                    washed: false,
                },
            )
        };
        let swimmer = app.world_mut().spawn(wounds(wet)).id();
        let walker = app.world_mut().spawn(wounds(dry)).id();
        app.update();
        assert_eq!(
            app.world().resource::<Stains>().plumes.len(),
            1,
            "no thread of blood"
        );
        assert!(
            app.world().get::<Wounds>(swimmer).unwrap().washed,
            "not washed"
        );
        assert!(
            !app.world().get::<Wounds>(walker).unwrap().washed,
            "washed on dry land"
        );
        app.update();
        assert_eq!(
            app.world().resource::<Stains>().plumes.len(),
            1,
            "a thread every frame"
        );
    }

    #[test]
    fn blood_upstairs_over_a_pond_lies_on_the_floor() {
        let (wet, _) = wet_and_dry();
        let mut stains = Stains::default();
        let mut up = splat(wet, 0.0);
        up.storey = 1;
        stains.add(up);
        assert!(stains.plumes.is_empty());
        assert_eq!(stains.splats.len(), 1);
    }

    #[test]
    fn the_dye_holds_how_many_then_each_plume_in_a_column() {
        let plume = Plume {
            at: Vec2::new(10.0, -20.0),
            born: 5.0,
            strength: 0.75,
            colour: Vec3::new(0.3, 0.0, 0.01),
            radius: 4.0,
        };
        let bytes = dyed(&[plume; PLUMES + 3]);
        let texel = |x: usize, y: usize| -> [f32; 4] {
            let at = (y * (PLUMES + 1) + x) * 16;
            std::array::from_fn(|n| {
                f32::from_le_bytes(bytes[at + n * 4..at + n * 4 + 4].try_into().unwrap())
            })
        };
        assert_eq!(bytes.len(), (PLUMES + 1) * 2 * 16);
        assert_eq!(texel(0, 0)[0], PLUMES as f32, "more than it holds");
        assert_eq!(texel(1, 0), [10.0, -20.0, 5.0, 0.75]);
        assert_eq!(texel(PLUMES, 1), [0.3, 0.0, 0.01, 4.0]);
    }

    #[test]
    fn a_splat_is_laid_where_it_fell_and_nowhere_else() {
        let side = 16;
        let field = laid(&[splat(Vec2::new(2.0, 2.0), 0.0)], Vec2::ZERO, side, 1, 0.0);
        assert!(cover(&field, side, 8, 8) > 200, "under it");
        assert_eq!(cover(&field, side, 1, 1), 0, "a tile off");
        assert_eq!(cover(&field, side, 15, 15), 0);
    }

    #[test]
    fn a_storey_is_laid_in_its_own_layer() {
        let side = 16;
        let mut upstairs = splat(Vec2::new(2.0, 2.0), 0.0);
        upstairs.storey = 1;
        let field = laid(&[upstairs], Vec2::ZERO, side, 2, 0.0);
        assert_eq!(cover(&field, side, 8, 8), 0, "not on the ground");
        assert!(cover(&field, side, 8, 8 + side) > 200);
    }

    #[test]
    fn nothing_is_laid_aboard() {
        assert_eq!(layer(None), Some(0));
        assert_eq!(layer(Some(&Storey(2))), Some(2));
        assert_eq!(layer(Some(&Storey::ABOARD)), None);
    }

    #[test]
    fn blood_dries_darker_and_is_gone_in_the_end() {
        let fresh = drawn(&splat(Vec2::ZERO, 0.0), 0.0);
        let dried = drawn(&splat(Vec2::ZERO, 0.0), DRY);
        assert!(dried.0.x < fresh.0.x);
        assert_eq!(dried.1, 1.0, "dry, not yet fading");
        assert_eq!(drawn(&splat(Vec2::ZERO, 0.0), GONE).1, 0.0);
    }

    #[test]
    fn a_pool_spreads_rather_than_appearing() {
        let mut spreading = splat(Vec2::ZERO, 0.0);
        spreading.spreads = SPREADS;
        assert!(drawn(&spreading, 0.5).2 < drawn(&spreading, SPREADS).2);
        assert_eq!(drawn(&spreading, SPREADS * 2.0).2, 1.0);
    }

    fn struck(veins: Option<Veins>) -> usize {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<crate::world::clock::Clock>()
            .init_resource::<Stains>()
            .add_message::<Splash>()
            .add_systems(Update, spill);
        let mut body = app.world_mut().spawn((
            Health::new(100),
            GlobalTransform::default(),
            Felt {
                was: 100,
                since: -SETTLING,
            },
        ));
        if let Some(veins) = veins {
            body.insert(veins);
        }
        let body = body.id();
        app.world_mut().get_mut::<Health>(body).unwrap().take(30);
        app.update();
        app.world().resource::<Stains>().splats.len()
    }

    #[test]
    fn a_fall_in_health_is_a_wound_and_a_dry_body_sheds_nothing() {
        assert!(struck(None) > 0, "red by default");
        assert!(struck(Some(Veins(Some(Blood::Ichor)))) > 0);
        assert_eq!(struck(Some(Veins(None))), 0, "a construct");
    }

    #[test]
    fn a_tag_packs_its_cuts_blood_and_drying() {
        let who = Entity::from_raw_u32(9).unwrap();
        let tag = Bloodied::packed(3, Blood::Black, 7, who).0;
        assert_eq!(tag & 15, 3);
        assert_eq!(tag >> 4 & 3, 2);
        assert_eq!(tag >> 6 & 3, 3, "dried as far as it goes");
        assert_eq!(tag >> 8, Bloodied::packed(1, Blood::Red, 0, who).0 >> 8);
        assert_eq!(tag >> 20, 0, "the anchor's bits are left clear");
    }

    #[test]
    fn an_anchor_packs_signed_into_the_top_twelve_bits() {
        let at = |across, chest| Anchored { across, chest };
        let tag = at(-9, 43).on(0x000b_cdef);
        assert_eq!(tag & 0x000f_ffff, 0x000b_cdef);
        assert_eq!(tag >> 20 & 1, 1, "anchored");
        assert_eq!(((tag << 6) as i32) >> 27, -9, "the shader's read of across");
        assert_eq!(tag >> 26, 43);
        assert_eq!(at(-40, 99).on(0), at(-16, 63).on(0), "clamped, not wrapped");
    }

    #[test]
    fn a_body_with_no_anchor_is_told_of_none() {
        let bloodied = Bloodied(0x000b_cdef);
        assert_eq!(bloodied.tag(None), 0x000b_cdef);
        assert_eq!(bloodied.tag(Some(&Anchored::default())) >> 20 & 1, 1);
    }

    fn cut_open(health: u32, dead: bool) -> Option<Bloodied> {
        let mut app = App::new();
        app.init_resource::<Time>().add_systems(Update, close);
        let mut pool = Health::new(100);
        pool.take(100 - health);
        let body = app
            .world_mut()
            .spawn((
                pool,
                Wounds {
                    open: CUTS,
                    blood: Blood::Red,
                    last: 0.0,
                    trails: 0.0,
                    washed: false,
                },
            ))
            .id();
        if dead {
            app.world_mut().entity_mut(body).insert(Dead);
        }
        app.update();
        app.world().get::<Bloodied>(body).copied()
    }

    #[test]
    fn health_coming_back_closes_cuts() {
        assert_eq!(cut_open(90, false).map(|tag| tag.0 & 15), Some(1));
        assert_eq!(cut_open(50, false).map(|tag| tag.0 & 15), Some(4));
        assert_eq!(cut_open(100, false), None, "whole again");
        assert_eq!(
            cut_open(0, true).map(|tag| tag.0 & 15),
            Some(u32::from(CUTS))
        );
    }

    #[test]
    fn a_harder_blow_throws_more() {
        let mut light = Stains::default();
        light.wounded(Vec2::ZERO, 0, 0.02, Blood::Red, 7, 0.0);
        let mut heavy = Stains::default();
        heavy.wounded(Vec2::ZERO, 0, 0.5, Blood::Red, 7, 0.0);
        assert!(heavy.splats.len() > light.splats.len());
    }

    #[test]
    fn the_oldest_goes_first_past_the_most() {
        let mut stains = Stains::default();
        for born in 0..=MOST {
            stains.add(splat(Vec2::ZERO, born as f32));
        }
        assert_eq!(stains.splats.len(), MOST);
        assert_eq!(stains.splats[0].born, 1.0);
    }
}
