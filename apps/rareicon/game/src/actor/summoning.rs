//! Agis, who answers a summoning (`docs/npcdb/agis.mdx`). Five acts: arriving,
//! wrath, giving, rising (the giving played backwards), leaving. The first
//! three fill the cast exactly, their hold derived from the spell row's
//! `cast_time_ms`; the cast ends with the giving, so the last two outlive it.
//! The hole he leaves is its own [`Hole`] entity, and the minion climbs out of
//! it after he has gone.

use crate::iso::Sprite;
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageLoaderSettings;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;

use crate::GameSet;
use crate::actor::minion;
use crate::actor::player::OVERLAY_Z;
use crate::actor::spell::{Gathering, Interrupted, Spell, Woven};
use crate::actor::vitals::Health;
use crate::scenery::flora::sort_z_at;
use crate::world::chunk::TILE_SIZE;

/// The pack ships each act as one row, up to 22400px wide, past the 16384 a
/// GPU texture allows, so every act is re-laid as a grid this many wide.
const COLUMNS: u32 = 8;

/// Square across every sheet; 320 is the only size that divides them all. A
/// width that divides is not proof (the other Agis sheet tiled wrong
/// perfectly), see [`the_sheets_are_cut_where_the_figures_actually_end`].
const FRAME: UVec2 = UVec2::splat(320);

/// [`Act::Rising`] is the giving played backwards; the pack has no rising sheet.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Act {
    Arriving,
    Wrath,
    Giving,
    Rising,
    Leaving,
}

/// How many of the giving's last frames the churn uses: the longest tail that
/// is only the hole, with no arm still falling.
const MOUTH: u32 = 8;

/// Steps in one forth-and-back over [`MOUTH`] without holding either end.
const SWAY: u32 = 2 * (MOUTH - 1);

/// The frames repeat, so the hole growing (by a fifth, over [`GAPING`] rounds)
/// is what shows it still working.
const GAPES: f32 = 1.2;

const GAPING: u32 = 3;

/// Multiple of the minion's surfacing time the hole stays open; shutting on
/// the beat reads as a spawn point switching off.
const LINGERS: f32 = 1.5;

/// Fraction of the hole's last stretch spent fading; the rest is full strength.
const SHUTTING: f32 = 0.3;

/// Below whatever stands at the same spot, so the minion draws in front of it.
const HOLE_DEPTH: f32 = 1.0;

/// Radians either side of upright, one sway per round of frames, so a few
/// looped frames read as working rather than stuck. Rotated about the hole
/// ([`pit_from_centre`]), not the cell centre.
const CHURN_SPIN: f32 = 0.10;

/// The acts the cast time is shared among.
const GATHERING: [Act; 3] = [Act::Arriving, Act::Wrath, Act::Giving];

const AFTER: [Act; 2] = [Act::Rising, Act::Leaving];

/// In [`Act::sheet`] order. Four, not five: the rising has no sheet.
const SHEETS: [Act; 4] = [Act::Arriving, Act::Wrath, Act::Giving, Act::Leaving];

/// Every act, in the order he plays them.
pub(crate) const ACTS: [Act; 5] = [
    Act::Arriving,
    Act::Wrath,
    Act::Giving,
    Act::Rising,
    Act::Leaving,
];

impl Act {
    pub(crate) fn file(self) -> &'static str {
        match self {
            Act::Arriving => "demon/teleport-in.png",
            Act::Wrath => "demon/wrath.png",
            Act::Giving | Act::Rising => "demon/giving.png",
            Act::Leaving => "demon/teleport-out.png",
        }
    }

    /// Checked against the art by [`every_act_is_drawn_as_long_as_it_says`].
    pub(crate) fn frames(self) -> u32 {
        match self {
            Act::Arriving => 30,
            Act::Wrath => 70,
            Act::Giving | Act::Rising => 65,
            Act::Leaving => 25,
        }
    }

    /// Giving and rising share one, so this is not the act's own index.
    fn sheet(self) -> u32 {
        match self {
            Act::Arriving => 0,
            Act::Wrath => 1,
            Act::Giving | Act::Rising => 2,
            Act::Leaving => 3,
        }
    }

    fn backwards(self) -> bool {
        matches!(self, Act::Rising)
    }

    pub(crate) fn cell(self, step: u32) -> usize {
        let step = step.min(self.frames().saturating_sub(1));
        if self.backwards() {
            (self.frames() - 1 - step) as usize
        } else {
            step as usize
        }
    }

    fn then(self) -> Option<Act> {
        match self {
            Act::Arriving => Some(Act::Wrath),
            Act::Wrath => Some(Act::Giving),
            // Held on its last frame until the spell lets go. See [`loom`].
            Act::Giving => None,
            Act::Rising => Some(Act::Leaving),
            Act::Leaving => None,
        }
    }
}

/// Seconds per frame of the two closing acts, which nothing waits on. Kept
/// near the gathering pace so the film has one tempo.
pub(crate) const AFTER_HOLD: f32 = 0.065;

/// Scale of the 320px art; still three or four times the caster's height.
pub(crate) const LOOM: f32 = 0.30;

/// World units in front of (below) the caster: clear of them, plainly theirs.
/// `spell::has_room` clears the ground for this.
const AHEAD: Vec2 = Vec2::new(0.0, -1.5 * TILE_SIZE as f32);

/// World units from his feet up to his cell's middle.
const RIDES: f32 = 34.0;

/// At his feet, so the iso card stands him on the ground there; anchored at
/// his middle it stood that on the ground and buried his lower half.
pub(crate) fn feet_anchor() -> Anchor {
    Anchor(Vec2::new(0.0, -RIDES / (FRAME.y as f32 * LOOM)))
}

/// Centre of the pit in the giving's last cell, in cell pixels, measured off
/// the art. Checked by [`the_pit_is_where_the_spell_thinks_it_is`].
const PIT: Vec2 = Vec2::new(163.5, 258.9);

/// Extent of the last cell's ink, in cell pixels, flecks included, so the
/// solid hole is smaller. `actor::minion` sizes its heap against this.
const PIT_SPAN: Vec2 = Vec2::new(192.0, 124.0);

/// [`PIT_SPAN`] in world units. [`GAPES`] only grows it, so anything sized to
/// fit this fits throughout.
pub fn pit_span() -> Vec2 {
    PIT_SPAN * LOOM
}

/// Where the ground opens relative to the caster's feet, in world units. See
/// `minion::raise`.
pub fn seam() -> Vec2 {
    Vec2::Y * RIDES + pit_from_centre()
}

/// [`PIT`] relative to the sprite's middle in world units, y flipped. The arm
/// the churn rocks about, so the hole stays put while he swings.
fn pit_from_centre() -> Vec2 {
    let off = PIT - FRAME.as_vec2() / 2.0;
    Vec2::new(off.x * LOOM, -off.y * LOOM)
}

/// Health Agis takes for answering. Health does not regenerate, so this is a
/// real cost rather than a wait.
const TITHE: u32 = 8;

/// Sprite alpha; the pack draws his arrival and exit, so there is no fade.
const FULL: f32 = 1.0;

/// The sheets as shipped, until [`regrid_sheets`] re-lays them.
#[derive(Resource)]
struct RawAgis(Vec<Handle<Image>>);

/// The sheets were not what was expected; loading them again would say so again.
#[derive(Resource)]
struct AgisRefused;

#[derive(Resource)]
pub(crate) struct AgisArt {
    sheets: Vec<(Handle<Image>, Handle<TextureAtlasLayout>)>,
}

impl AgisArt {
    pub(crate) fn of(&self, act: Act) -> &(Handle<Image>, Handle<TextureAtlasLayout>) {
        &self.sheets[act.sheet() as usize]
    }
}

fn rows_for(frames: u32) -> u32 {
    frames.div_ceil(COLUMNS)
}

/// `None` if the sheet is not 8-bit rgba or not a single row of `frames` cells.
fn regrid(sheet: &Image, frames: u32) -> Option<Image> {
    let source = sheet.data.as_ref()?;
    let (from_width, from_height) = (sheet.width(), sheet.height());
    if source.len() != (from_width * from_height * 4) as usize
        || from_height != FRAME.y
        || from_width != FRAME.x * frames
    {
        return None;
    }

    let rows = rows_for(frames);
    let width = COLUMNS * FRAME.x;
    let height = rows * FRAME.y;
    let mut data = vec![0u8; (width * height * 4) as usize];

    for frame in 0..frames {
        let (column, row) = (frame % COLUMNS, frame / COLUMNS);
        for line in 0..FRAME.y as usize {
            let from = (line * from_width as usize + (frame * FRAME.x) as usize) * 4;
            let to = (((row * FRAME.y) as usize + line) * width as usize
                + (column * FRAME.x) as usize)
                * 4;
            let run = FRAME.x as usize * 4;
            data[to..to + run].copy_from_slice(&source[from..from + run]);
        }
    }

    Some(Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    ))
}

/// The ground is open and Agis is leaving: what `actor::minion` waits for.
/// Carries a position because the caster may have walked off.
#[derive(Message)]
pub struct Opened {
    pub who: Entity,
    /// So `minion` can read its terms off the row.
    pub spell: Spell,
    /// World units, already the seam.
    pub at: Vec2,
}

/// The hole he leaves: the giving's last [`MOUTH`] frames on their own entity,
/// on the ground. Shuts once the minion is out.
#[derive(Component)]
struct Hole {
    caster: Entity,
    step: u32,
    timer: Timer,
    /// Starts once something is out; despawns when it ends.
    shut: Option<Timer>,
}

/// Forth and back rather than looped, which snaps visibly at the seam. Starts
/// on the giving's final frame so the hole is open on the step it appears.
fn hole_cell(step: u32) -> usize {
    let into = step % SWAY;
    let along = if into < MOUTH { into } else { SWAY - into };
    (Act::Giving.frames() - 1 - along) as usize
}

/// Anchored at [`PIT`], so the transform is the hole and rotation turns it in
/// place.
fn hole_anchor() -> Anchor {
    let off = PIT / FRAME.as_vec2() - 0.5;
    Anchor(Vec2::new(off.x, -off.y))
}

fn open(commands: &mut Commands, art: &AgisArt, caster: Entity, feet: Vec2) {
    let (image, layout) = art.of(Act::Giving);
    commands.spawn((
        Hole {
            caster,
            step: 0,
            timer: Timer::from_seconds(AFTER_HOLD, TimerMode::Repeating),
            shut: None,
        },
        Sprite {
            image: image.clone(),
            texture_atlas: Some(TextureAtlas {
                layout: layout.clone(),
                index: hole_cell(0),
            }),
            color: Color::WHITE.with_alpha(FULL),
            ..default()
        },
        hole_anchor(),
        // A mouth in the ground, drawn foreshortened; stood up, its near half
        // was underground.
        crate::iso::Lies,
        Transform::from_translation((feet + seam()).extend(sort_z_at(feet.y) - HOLE_DEPTH))
            .with_scale(Vec3::splat(LOOM)),
    ));
}

/// Rotation phase includes the frame's progress, so the rocking is smooth.
fn churn(
    mut commands: Commands,
    time: Res<Time>,
    mut opened: MessageReader<Opened>,
    mut holes: Query<(Entity, &mut Hole, &mut Sprite, &mut Transform)>,
) {
    for out in opened.read() {
        for (_, mut hole, _, _) in &mut holes {
            if hole.caster == out.who && hole.shut.is_none() {
                hole.shut = Some(Timer::from_seconds(
                    minion::SURFACING * LINGERS,
                    TimerMode::Once,
                ));
            }
        }
    }

    for (entity, mut hole, mut sprite, mut at) in &mut holes {
        if hole.timer.tick(time.delta()).just_finished() {
            hole.step = hole.step.wrapping_add(1);
            if let Some(atlas) = sprite.texture_atlas.as_mut() {
                atlas.index = hole_cell(hole.step);
            }
        }

        let phase = (hole.step % SWAY) as f32 + hole.timer.fraction();
        at.rotation =
            Quat::from_rotation_z(CHURN_SPIN * (phase / SWAY as f32 * std::f32::consts::TAU).sin());

        // Eased so it arrives at its size rather than stopping dead.
        let worked = ((hole.step as f32 + hole.timer.fraction()) / (SWAY * GAPING) as f32).min(1.0);
        let gape = 1.0 + (GAPES - 1.0) * (1.0 - (1.0 - worked) * (1.0 - worked));
        at.scale = Vec3::splat(LOOM * gape);

        // A fade, not the frames reversed: the frames before this have arms
        // in them.
        let Some(shut) = hole.shut.as_mut() else {
            continue;
        };
        if shut.tick(time.delta()).is_finished() {
            commands.entity(entity).despawn();
            continue;
        }
        let left = 1.0 - shut.fraction();
        sprite.color = Color::WHITE.with_alpha(FULL * (left / SHUTTING).min(1.0));
    }
}

#[derive(Component)]
struct Agis {
    /// Followed while casting, then planted -- see [`loom`].
    caster: Entity,
    act: Act,
    step: u32,
    timer: Timer,
    planted: Option<Vec2>,
    /// Set when the spell completes, paid out as he leaves; a broken-off cast
    /// never sets it, so nothing is handed over.
    owes: Option<Spell>,
    /// His art is loaded per summoning; see [`fetch_art`].
    dressed: bool,
}

pub struct SummoningPlugin;

impl Plugin for SummoningPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Opened>().add_systems(
            Update,
            // In order so a summoning completed this frame turns him this
            // frame, and a hole hears about the minion the frame it is sent.
            (
                fetch_art,
                regrid_sheets.run_if(resource_exists::<RawAgis>),
                answer,
                dress.run_if(resource_exists::<AgisArt>),
                finish,
                loom,
                churn,
                release_art,
            )
                .chain()
                .in_set(GameSet::Simulate),
        );
    }
}

/// On the cast rather than at startup: the grids are about 85 MB of texture and
/// only a summoning shows them, while its twelve-second cast is far longer
/// than a megabyte of sheets takes to arrive.
fn fetch_art(
    mut commands: Commands,
    assets: Res<AssetServer>,
    casting: Query<&Gathering>,
    have: Option<Res<AgisArt>>,
    loading: Option<Res<RawAgis>>,
    refused: Option<Res<AgisRefused>>,
    way: Option<Res<State<crate::front::Way>>>,
) {
    if have.is_some() || loading.is_some() || refused.is_some() {
        return;
    }
    if casting.iter().any(|gathering| gathering.spell.summons()) || crate::museum::open(way) {
        load_sheets(&mut commands, &assets);
    }
}

/// Once the last summoning has played out, so the texture is held only while
/// something draws it.
fn release_art(
    mut commands: Commands,
    casting: Query<&Gathering>,
    figures: Query<(), With<Agis>>,
    holes: Query<(), With<Hole>>,
    have: Option<Res<AgisArt>>,
    loading: Option<Res<RawAgis>>,
    way: Option<Res<State<crate::front::Way>>>,
) {
    if have.is_none() && loading.is_none() {
        return;
    }
    if casting.iter().any(|gathering| gathering.spell.summons())
        || crate::museum::open(way)
        || !figures.is_empty()
        || !holes.is_empty()
    {
        return;
    }
    commands.remove_resource::<AgisArt>();
    commands.remove_resource::<RawAgis>();
}

/// In [`Act::sheet`] order. Loaded as `MAIN_WORLD` data: an ordinary load
/// uploads the 22400px originals to the GPU, which refuses them and shuts the
/// game down. Only the grids [`regrid`] builds reach the card.
fn load_sheets(commands: &mut Commands, assets: &AssetServer) {
    let sheets = SHEETS
        .iter()
        .map(|act| {
            assets
                .load_builder()
                .with_settings(|settings: &mut ImageLoaderSettings| {
                    settings.asset_usage = RenderAssetUsages::MAIN_WORLD;
                })
                .load(act.file())
        })
        .collect();
    commands.insert_resource(RawAgis(sheets));
}

/// Polls until every sheet has loaded, then removes [`RawAgis`] to stop. On an
/// unexpected sheet nothing looms, but the summoning still works: see [`loom`].
fn regrid_sheets(
    mut commands: Commands,
    raw: Res<RawAgis>,
    mut images: ResMut<Assets<Image>>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
) {
    let mut laid = Vec::with_capacity(raw.0.len());
    for (act, handle) in SHEETS.iter().zip(&raw.0) {
        let Some(sheet) = images.get(handle) else {
            return;
        };
        let Some(grid) = regrid(sheet, act.frames()) else {
            warn!("the Agis sheets are not what was expected; nothing will loom");
            commands.remove_resource::<RawAgis>();
            commands.insert_resource(AgisRefused);
            return;
        };
        laid.push((grid, act.frames()));
    }

    let sheets = laid
        .into_iter()
        .map(|(grid, frames)| {
            (
                images.add(grid),
                layouts.add(TextureAtlasLayout::from_grid(
                    FRAME,
                    COLUMNS,
                    rows_for(frames),
                    None,
                    None,
                )),
            )
        })
        .collect();
    commands.insert_resource(AgisArt { sheets });
    commands.remove_resource::<RawAgis>();
}

/// Derived so the three gathering acts fill exactly a cast of `seconds`.
fn gathering_hold(seconds: f32) -> f32 {
    let frames: u32 = GATHERING.iter().map(|act| act.frames()).sum();
    if frames == 0 {
        return AFTER_HOLD;
    }
    seconds / frames as f32
}

fn answer(mut commands: Commands, casting: Query<(Entity, &Gathering)>, figures: Query<&Agis>) {
    for (caster, gathering) in &casting {
        if !gathering.spell.summons() {
            continue;
        }
        if figures.iter().any(|agis| agis.caster == caster) {
            continue;
        }
        commands.spawn((
            Agis {
                caster,
                act: GATHERING[0],
                step: 0,
                timer: Timer::from_seconds(
                    gathering_hold(gathering.spell.gathering()),
                    TimerMode::Repeating,
                ),
                planted: None,
                owes: None,
                dressed: false,
            },
            Sprite {
                color: Color::WHITE.with_alpha(FULL),
                ..default()
            },
            Visibility::Hidden,
            feet_anchor(),
            // The pit he opens is drawn below his feet.
            crate::iso::Overhangs,
            Transform::from_scale(Vec3::splat(LOOM)),
        ));
    }
}

/// A figure that waited for his art opens with what is left of the cast, so
/// the giving still ends as the spell does rather than being cut off by it.
fn dress(
    art: Res<AgisArt>,
    casting: Query<&Gathering>,
    mut figures: Query<(&mut Agis, &mut Sprite, &mut Visibility)>,
) {
    for (mut agis, mut sprite, mut showing) in &mut figures {
        if agis.dressed {
            continue;
        }
        agis.dressed = true;
        if agis.act == GATHERING[0]
            && agis.step == 0
            && let Ok(gathering) = casting.get(agis.caster)
        {
            let left = gathering.spell.gathering() * (1.0 - gathering.fraction());
            agis.timer = Timer::from_seconds(gathering_hold(left), TimerMode::Repeating);
        }
        let (image, layout) = art.of(agis.act);
        sprite.image = image.clone();
        sprite.texture_atlas = Some(TextureAtlas {
            layout: layout.clone(),
            index: agis.act.cell(agis.step),
        });
        *showing = Visibility::Inherited;
    }
}

/// A completed cast sends him into the rising and takes [`TITHE`]; a broken
/// one skips to leaving and takes nothing.
fn finish(
    art: Option<Res<AgisArt>>,
    mut woven: MessageReader<Woven>,
    mut broken: MessageReader<Interrupted>,
    mut commands: Commands,
    mut figures: Query<(&mut Agis, &mut Sprite)>,
    mut casters: Query<(&mut Health, &Transform)>,
) {
    let turn = |caster: Entity, to: Act, figures: &mut Query<(&mut Agis, &mut Sprite)>| {
        for (mut agis, mut sprite) in figures.iter_mut() {
            if agis.caster != caster || AFTER.contains(&agis.act) {
                continue;
            }
            agis.act = to;
            agis.step = 0;
            agis.timer = Timer::from_seconds(AFTER_HOLD, TimerMode::Repeating);
            if let Some(art) = art.as_deref().filter(|_| agis.dressed) {
                let (image, layout) = art.of(to);
                sprite.image = image.clone();
                sprite.texture_atlas = Some(TextureAtlas {
                    layout: layout.clone(),
                    index: to.cell(0),
                });
            }
        }
    };

    for cast in woven.read() {
        if !cast.spell.summons() {
            continue;
        }
        turn(cast.who, Act::Rising, &mut figures);
        for (mut agis, _) in figures.iter_mut() {
            if agis.caster == cast.who && agis.owes.is_none() {
                agis.owes = Some(cast.spell);
            }
        }

        // Off the pool directly, not as a `Hurt`: armour must not reduce a
        // tithe, and nothing flinches. Never the last point.
        if let Ok((mut health, at)) = casters.get_mut(cast.who) {
            let spare = health.now().saturating_sub(crate::actor::stats::SCALE);
            health.take((TITHE * crate::actor::stats::SCALE).min(spare));

            // At the caster, who has stood still: moving breaks a cast.
            if let Some(art) = art.as_deref() {
                open(
                    &mut commands,
                    art,
                    cast.who,
                    at.translation.truncate() + AHEAD,
                );
            }
        }
    }
    for cut in broken.read() {
        if cut.spell.summons() {
            turn(cut.who, Act::Leaving, &mut figures);
        }
    }
}

/// Undressed he holds still while his art loads, so a first summoning is seen
/// from the start; with none coming he plays on unseen, since the minion waits
/// on [`Opened`].
fn loom(
    mut commands: Commands,
    time: Res<Time>,
    art: Option<Res<AgisArt>>,
    loading: Option<Res<RawAgis>>,
    mut figures: Query<(Entity, &mut Agis, &mut Sprite, &mut Transform)>,
    casters: Query<&Transform, Without<Agis>>,
    mut opened: MessageWriter<Opened>,
) {
    for (entity, mut agis, mut sprite, mut at) in &mut figures {
        // Follows the caster while they are asking, then stays put so they can
        // walk off.
        let here = match agis.planted {
            Some(spot) => spot,
            None => match casters.get(agis.caster) {
                Ok(caster) => {
                    let feet = caster.translation.truncate() + AHEAD;
                    if AFTER.contains(&agis.act) {
                        agis.planted = Some(feet);
                    }
                    feet
                }
                Err(_) => {
                    let feet = at.translation.truncate();
                    agis.planted = Some(feet);
                    feet
                }
            },
        };
        at.translation = here.extend(sort_z_at(here.y) + OVERLAY_Z);

        if !agis.dressed && loading.is_some() {
            continue;
        }
        if !agis.timer.tick(time.delta()).just_finished() {
            continue;
        }
        agis.step += 1;

        if agis.step < agis.act.frames() {
            if let Some(atlas) = sprite.texture_atlas.as_mut() {
                atlas.index = agis.act.cell(agis.step);
            }
            continue;
        }

        // The giving holds its last frame until the spell lets go.
        let Some(next) = agis.act.then() else {
            if agis.act == Act::Leaving {
                commands.entity(entity).despawn();
            } else {
                agis.step = agis.act.frames() - 1;
                sprite.color = Color::WHITE.with_alpha(FULL);
            }
            continue;
        };

        // Sent as he starts leaving, not at despawn, which left an empty hole
        // for a second and a half.
        if next == Act::Leaving
            && let Some(spell) = agis.owes.take()
        {
            opened.write(Opened {
                who: agis.caster,
                spell,
                at: here + seam(),
            });
        }

        agis.act = next;
        agis.step = 0;
        let Some(art) = art.as_deref().filter(|_| agis.dressed) else {
            continue;
        };
        let (image, layout) = art.of(next);
        sprite.image = image.clone();
        sprite.texture_atlas = Some(TextureAtlas {
            layout: layout.clone(),
            index: next.cell(0),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACTS: [Act; 5] = [
        Act::Arriving,
        Act::Wrath,
        Act::Giving,
        Act::Rising,
        Act::Leaving,
    ];

    fn pack(act: Act) -> Option<image::RgbaImage> {
        let art = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join(act.file());
        image::open(art).ok().map(|sheet| sheet.to_rgba8())
    }

    /// The limit the card refused (`Dimension X value 22400 exceeds the limit
    /// of 16384`), guaranteed on every targeted desktop GPU.
    const TEXTURE_LIMIT: u32 = 16384;

    #[test]
    fn no_sheet_is_used_at_a_size_a_gpu_will_refuse() {
        // Checked on the grid, which is what reaches the card.
        for act in SHEETS {
            let wide = COLUMNS * FRAME.x;
            let tall = rows_for(act.frames()) * FRAME.y;
            assert!(
                wide <= TEXTURE_LIMIT && tall <= TEXTURE_LIMIT,
                "{act:?} is laid out {wide}x{tall}, past the {TEXTURE_LIMIT} a texture may be"
            );
        }
    }

    #[test]
    fn the_sheets_as_shipped_are_why_the_regrid_exists() {
        // Pins that the raw art really is too wide, so nobody drops the regrid.
        // Quiet when the art is not in the checkout.
        let mut checked = 0;
        for act in SHEETS {
            let Some(sheet) = pack(act) else {
                continue;
            };
            checked += 1;
            assert_eq!(
                sheet.height(),
                FRAME.y,
                "{act:?} is not the single row this reflows"
            );
        }
        if checked == 0 {
            return;
        }
        let widest = SHEETS
            .iter()
            .map(|act| FRAME.x * act.frames())
            .max()
            .unwrap_or(0);
        assert!(
            widest > TEXTURE_LIMIT,
            "the widest sheet is {widest}, which a GPU would take as it is"
        );
    }

    #[test]
    fn every_frame_lands_somewhere_in_its_grid() {
        for act in ACTS {
            let cells = COLUMNS * rows_for(act.frames());
            assert!(
                act.frames() <= cells,
                "{act:?} has {} frames and a grid of {cells}",
                act.frames()
            );
            for step in 0..act.frames() {
                assert!(
                    (act.cell(step) as u32) < cells,
                    "{act:?} at step {step} asks for cell {} of {cells}",
                    act.cell(step)
                );
            }
        }
    }

    #[test]
    fn every_act_is_drawn_as_long_as_it_says() {
        for act in ACTS {
            let Some(sheet) = pack(act) else {
                continue;
            };
            assert_eq!(
                sheet.height(),
                FRAME.y,
                "{:?} is drawn in more than the one row this cuts",
                act
            );
            assert_eq!(
                sheet.width(),
                FRAME.x * act.frames(),
                "{:?} is {} wide and this cuts {} frames of {}",
                act,
                sheet.width(),
                act.frames(),
                FRAME.x
            );
        }
    }

    #[test]
    fn the_sheets_are_cut_where_the_figures_actually_end() {
        // Clear columns are gaps between figures and must not fall across a
        // cell's middle. Wrath is checked since every frame holds a whole
        // figure.
        let Some(sheet) = pack(Act::Wrath) else {
            return;
        };
        let middle = FRAME.x / 3;
        let mut across = 0;
        for x in 0..sheet.width() {
            let clear = (0..sheet.height()).all(|y| sheet.get_pixel(x, y).0[3] == 0);
            let into = x % FRAME.x;
            if clear && into >= middle && into < FRAME.x - middle {
                across += 1;
            }
        }
        let whole = sheet.width() / 3;
        assert!(
            across < whole,
            "{across} clear columns fall across a cell's middle, \
             which is a sheet cut somewhere other than {}",
            FRAME.x
        );
    }

    #[test]
    fn the_hole_shows_nothing_but_the_end_of_the_death() {
        let last = Act::Giving.frames();
        for step in 0..SWAY * 4 {
            let cell = hole_cell(step) as u32;
            assert!(
                cell >= last - MOUTH && cell < last,
                "the hole shows cell {cell}, which is not one of the \
                 giving's last {MOUTH}"
            );
        }

        assert_eq!(
            hole_cell(0),
            Act::Giving.cell(last - 1),
            "the hole does not open where the giving left off"
        );

        // Turns back rather than wrapping: never more than one cell per step.
        for step in 1..SWAY * 4 {
            let (was, now) = (hole_cell(step - 1), hole_cell(step));
            assert_eq!(
                was.abs_diff(now),
                1,
                "the hole jumps from cell {was} to {now} at step {step}"
            );
        }
        assert_eq!(hole_cell(0), hole_cell(SWAY));
        assert_eq!(hole_cell(3), hole_cell(SWAY + 3));
    }

    #[test]
    fn the_ritual_stands_in_the_ground_the_spell_cleared() {
        // `spell::ROOM` must cover [`AHEAD`] plus the hole, or a minion can
        // rise inside the tree the check let through.
        let cleared = crate::actor::spell::ROOM as f32 * TILE_SIZE as f32;
        let hole = (AHEAD + seam()).length();
        assert!(
            hole < cleared,
            "the ritual stands {hole} out and the spell only clears {cleared}"
        );
        assert!(AHEAD.y < 0.0, "the ritual stands behind the caster");
    }

    #[test]
    fn the_hole_is_gripped_by_the_hole() {
        let anchor = hole_anchor().as_vec();
        let back = (Vec2::new(anchor.x, -anchor.y) + 0.5) * FRAME.as_vec2();
        assert!(
            back.distance(PIT) < 0.01,
            "the hole is gripped at {back} and drawn at {PIT}"
        );
    }

    #[test]
    fn the_pit_is_where_the_spell_thinks_it_is() {
        // Re-measures [`PIT`] from the art so it cannot go stale.
        let Some(sheet) = pack(Act::Giving) else {
            return;
        };
        let last = Act::Giving.frames() - 1;
        let (mut sx, mut sy, mut n) = (0u64, 0u64, 0u64);
        let mut wide = (u32::MAX, 0u32);
        let mut tall = (u32::MAX, 0u32);
        for x in 0..FRAME.x {
            for y in 0..FRAME.y {
                if sheet.get_pixel(last * FRAME.x + x, y).0[3] > 16 {
                    sx += x as u64;
                    sy += y as u64;
                    n += 1;
                    wide = (wide.0.min(x), wide.1.max(x));
                    tall = (tall.0.min(y), tall.1.max(y));
                }
            }
        }
        assert!(n > 0, "the giving ends on an empty cell");
        let middle = Vec2::new(sx as f32 / n as f32, sy as f32 / n as f32);
        assert!(
            middle.distance(PIT) < 3.0,
            "the ground opens at {middle} and the spell raises minions at {PIT}"
        );

        let span = Vec2::new((wide.1 - wide.0 + 1) as f32, (tall.1 - tall.0 + 1) as f32);
        assert!(
            span.distance(PIT_SPAN) < 3.0,
            "the ground opens {span} across and the spell thinks {PIT_SPAN}"
        );
    }

    #[test]
    fn the_seam_is_under_the_caster_rather_than_off_in_a_field() {
        // A flipped sign in `seam` would put it a demon's height away.
        use crate::world::chunk::TILE_SIZE;

        let seam = seam();
        assert!(
            seam.length() < TILE_SIZE as f32,
            "the ground opens {seam} from the caster, which is not under them"
        );
        // Above the feet: he slumps forward, and forward is down the screen.
        assert!(seam.y > 0.0, "the hole opens behind the caster");
    }

    #[test]
    fn the_ritual_fills_exactly_the_cast_it_is_drawn_for() {
        use crate::actor::spell::Spell;

        let cast = Spell::SummonMinion.gathering();
        let hold = gathering_hold(cast);
        let frames: u32 = GATHERING.iter().map(|act| act.frames()).sum();
        assert!(
            (hold * frames as f32 - cast).abs() < 1e-3,
            "the ritual runs {}s against a {cast}s cast",
            hold * frames as f32
        );
    }

    #[test]
    fn the_ritual_is_paced_like_something_drawn_rather_than_a_slideshow() {
        // Falls out of the cast time; ten to sixty fps is where this art reads.
        use crate::actor::spell::Spell;

        let fps = 1.0 / gathering_hold(Spell::SummonMinion.gathering());
        assert!(
            (10.0..=60.0).contains(&fps),
            "the ritual runs at {fps} frames a second"
        );
    }

    #[test]
    fn the_acts_run_in_order_and_the_last_one_ends() {
        let mut act = GATHERING[0];
        let mut seen = vec![act];
        while let Some(next) = act.then() {
            assert!(!seen.contains(&next), "{next:?} comes round twice");
            seen.push(next);
            act = next;
        }
        assert_eq!(act, Act::Giving);

        let mut act = AFTER[0];
        let mut seen = vec![act];
        while let Some(next) = act.then() {
            assert!(!seen.contains(&next), "{next:?} comes round twice");
            seen.push(next);
            act = next;
        }
        assert_eq!(act, Act::Leaving, "the closing acts do not end at the exit");
    }

    #[test]
    fn the_rising_is_the_giving_backwards() {
        assert_eq!(Act::Rising.file(), Act::Giving.file());
        assert_eq!(Act::Rising.frames(), Act::Giving.frames());

        let last = Act::Giving.frames() - 1;
        assert_eq!(
            Act::Rising.cell(0),
            Act::Giving.cell(last),
            "he snaps when he starts putting himself together"
        );
        assert_eq!(Act::Rising.cell(last), Act::Giving.cell(0));
    }

    #[test]
    fn a_cell_never_runs_off_the_end_of_its_sheet() {
        // Including past the end, which `cell` is asked for as an act finishes.
        for act in ACTS {
            for step in 0..act.frames() + 3 {
                assert!(
                    act.cell(step) < act.frames() as usize,
                    "{act:?} at step {step} asks for cell {} of {}",
                    act.cell(step),
                    act.frames()
                );
            }
        }
    }

    fn npc(slug: &str) -> kbve_proto::kbve::npc::v1::Npc {
        use kbve_proto::kbve::npc::v1::NpcRegistry;
        use prost::Message;

        NpcRegistry::decode(kbve_registry::NPCDB)
            .expect("the baked npc registry decodes")
            .npcs
            .into_iter()
            .find(|npc| npc.r#ref == slug)
            .unwrap_or_else(|| panic!("{slug} has no row in the npc registry"))
    }

    #[test]
    fn the_ritual_matches_its_row() {
        // npcdb drives nothing at runtime; this keeps the row from going stale.
        let ritual = npc("agis").ritual.expect("agis answers a summoning");

        for (act, there) in [
            (Act::Arriving, ritual.arriving_frames),
            (Act::Wrath, ritual.wrath_frames),
            (Act::Giving, ritual.giving_frames),
            (Act::Leaving, ritual.leaving_frames),
        ] {
            assert_eq!(
                there,
                act.frames() as i32,
                "{act:?} is a different length in the tables"
            );
        }

        assert_eq!(Act::Rising.frames(), Act::Giving.frames());

        assert_eq!(
            ritual.churn_frames, MOUTH as i32,
            "the hole is made of a different number of frames in the tables"
        );
        assert_eq!(
            ritual.closing_ms,
            (AFTER_HOLD * 1000.0).round() as i32,
            "the closing acts run at a different pace in the tables"
        );
        assert_eq!(
            ritual.rides, RIDES as i32,
            "he is lifted a different distance in the tables"
        );
        assert_eq!(
            ritual.tithe, TITHE as i32,
            "he charges a different price in the tables"
        );
    }

    #[test]
    fn his_price_is_worth_paying_and_survivable() {
        let whole = npc("adventurer")
            .stats
            .expect("the adventurer has health")
            .max_hp as u32;

        assert!(TITHE > 0, "he answers for nothing at all");
        assert!(
            TITHE * 4 <= whole,
            "he takes {TITHE} of {whole}, which is most of a caster"
        );
        assert!(
            TITHE * 20 >= whole,
            "he takes {TITHE} of {whole}, which nobody would notice"
        );
    }

    #[test]
    fn he_never_takes_the_last_of_a_caster() {
        use crate::actor::stats::SCALE;

        let taken = |now: u32| (TITHE * SCALE).min(now.saturating_sub(SCALE));
        for now in [
            1,
            SCALE,
            2 * SCALE,
            TITHE * SCALE,
            (TITHE + 1) * SCALE,
            45 * SCALE,
        ] {
            let left = now - taken(now);
            assert!(
                left >= SCALE.min(now),
                "a caster on {now} was left with {left}"
            );
        }
        assert_eq!(taken(45 * SCALE), TITHE * SCALE);
    }

    fn unloaded() -> AgisArt {
        AgisArt {
            sheets: SHEETS
                .iter()
                .map(|_| (Handle::default(), Handle::default()))
                .collect(),
        }
    }

    fn ritual() -> App {
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_message::<Opened>()
            .add_message::<Woven>()
            .add_message::<Interrupted>()
            .add_systems(
                Update,
                (
                    answer,
                    dress.run_if(resource_exists::<AgisArt>),
                    finish,
                    loom,
                    churn,
                    release_art,
                )
                    .chain(),
            );
        app
    }

    fn tick(app: &mut App, seconds: f32) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(seconds));
        app.update();
    }

    #[test]
    fn his_art_is_let_go_once_the_summoning_is_over() {
        let mut app = ritual();
        app.insert_resource(unloaded());
        let caster = app
            .world_mut()
            .spawn((
                Transform::default(),
                Gathering::of(Spell::SummonMinion, Spell::SummonMinion.gathering()),
            ))
            .id();
        tick(&mut app, 0.1);
        assert!(
            app.world().contains_resource::<AgisArt>(),
            "the art was dropped mid-cast"
        );

        app.world_mut().entity_mut(caster).remove::<Gathering>();
        app.world_mut().write_message(Interrupted {
            who: caster,
            spell: Spell::SummonMinion,
        });
        tick(&mut app, 0.1);
        assert!(
            app.world().contains_resource::<AgisArt>(),
            "the art was dropped while he was still leaving"
        );

        for _ in 0..Act::Leaving.frames() + 5 {
            tick(&mut app, AFTER_HOLD);
        }
        let figures = app.world_mut().query::<&Agis>().iter(app.world()).count();
        assert_eq!(figures, 0, "he never left");
        assert!(
            !app.world().contains_resource::<AgisArt>(),
            "the art outlived the summoning"
        );
    }

    #[test]
    fn a_first_summoning_waits_for_his_art_rather_than_playing_unseen() {
        let mut app = ritual();
        app.insert_resource(RawAgis(Vec::new()));
        app.world_mut().spawn((
            Transform::default(),
            Gathering::of(Spell::SummonMinion, Spell::SummonMinion.gathering()),
        ));

        tick(&mut app, 0.0);
        tick(&mut app, 1.0);
        let (agis, showing) = app
            .world_mut()
            .query::<(&Agis, &Visibility)>()
            .single(app.world())
            .expect("he answers before his art has come");
        assert_eq!(agis.step, 0, "he played on while there was nothing to see");
        assert_eq!(*showing, Visibility::Hidden);

        app.world_mut().remove_resource::<RawAgis>();
        app.insert_resource(unloaded());
        tick(&mut app, 0.0);
        let (agis, showing) = app
            .world_mut()
            .query::<(&Agis, &Visibility)>()
            .single(app.world())
            .expect("he is still there");
        assert!(agis.dressed);
        assert_eq!(*showing, Visibility::Inherited, "dressed and still unseen");
    }

    #[derive(Resource, Default)]
    struct Heard(u32);

    fn hear(mut opened: MessageReader<Opened>, mut heard: ResMut<Heard>) {
        heard.0 += opened.read().count() as u32;
    }

    /// The minion waits on [`Opened`], so art that never comes must not take
    /// the summoning with it.
    #[test]
    fn with_no_art_coming_the_minion_still_rises() {
        let mut app = ritual();
        app.init_resource::<Heard>()
            .add_systems(Update, hear.after(loom));
        let caster = app
            .world_mut()
            .spawn((
                Transform::default(),
                Gathering::of(Spell::SummonMinion, Spell::SummonMinion.gathering()),
            ))
            .id();
        tick(&mut app, 0.0);

        app.world_mut().entity_mut(caster).remove::<Gathering>();
        app.world_mut().write_message(Woven {
            who: caster,
            spell: Spell::SummonMinion,
            toward: Vec2::ZERO,
        });
        for _ in 0..Act::Rising.frames() + 5 {
            tick(&mut app, AFTER_HOLD);
        }
        assert_eq!(app.world().resource::<Heard>().0, 1, "nothing rose");
    }

    #[test]
    fn he_looms_over_the_person_casting() {
        const CASTER_CELL: f32 = 64.0;

        let tall = FRAME.y as f32 * LOOM;
        assert!(
            tall > CASTER_CELL,
            "Agis stands {tall} against a {CASTER_CELL} pixel figure"
        );
        assert!(tall < FRAME.y as f32, "he is drawn at or above full size");
    }
}
