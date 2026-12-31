//! Ailments (poison so far). Every tick goes through [`Hurt`] with `guarded`
//! off, so damage has one road and a tick raises no guard. A second dose takes
//! the worse level and restarts rather than stacking. The body flushes green
//! only for each burst of motes, not for the whole ailment: a colour held for
//! the duration stops being read; the HUD chip carries the duration.
//! [`wash`] colours single-sprite bodies; rigs opt out with [`OwnColour`].

use crate::iso::Sprite;
use bevy::prelude::*;

use rareicon_world::WorldTime;
pub use rareicon_world::status::{Afflicted, Condition};

use crate::GameSet;
use crate::actor::vitals::{Dead, Hurt, Mirrored};
use crate::world::clock::Clock;

/// Sixteen 64px frames, 4x4, played once.
pub(crate) const SHEET: &str = "effects/poison.png";
pub(crate) const FRAME: UVec2 = UVec2::splat(64);
pub(crate) const COLUMNS: u32 = 4;
pub(crate) const ROWS: u32 = 4;
pub(crate) const MOTE_FRAMES: usize = (COLUMNS * ROWS) as usize;

/// Seconds per frame. A burst must stay shorter than the gap between ticks.
const MOTE_SECONDS: f32 = 0.055;

/// Clear of the head so the motes do not cover the figure. The z sits above a
/// dressed character's layer stack (~0.00032) and inside the 0.001 `flora`
/// leaves between rows.
pub(crate) const OVER_HEAD: f32 = 38.0;
const MOTE_Z: f32 = 0.0005;

/// The arrival is drawn bigger, slower and higher than a tick, so the ninth
/// second does not look as alarming as the first.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Burst {
    Arriving,
    Ticking,
}

impl Burst {
    pub(crate) fn scale(self) -> f32 {
        match self {
            Burst::Arriving => 1.0,
            Burst::Ticking => 0.45,
        }
    }

    pub(crate) fn frame_seconds(self) -> f32 {
        match self {
            Burst::Arriving => MOTE_SECONDS * 2.2,
            Burst::Ticking => MOTE_SECONDS,
        }
    }

    pub(crate) fn over_head(self) -> f32 {
        match self {
            Burst::Arriving => OVER_HEAD + 12.0,
            Burst::Ticking => OVER_HEAD,
        }
    }

    /// Derived from the burst length so the flush and the motes cannot drift.
    fn flush_seconds(self) -> f32 {
        self.frame_seconds() * MOTE_FRAMES as f32
    }
}

/// Real seconds between two of venom's ticks, which tests here count in; see
/// `rareicon_world::status`.
#[cfg(test)]
pub fn tick_seconds() -> f32 {
    Condition::Venom.every()
}

/// Ticks a dose of venom runs, whatever its level.
#[cfg(test)]
pub fn ticks_per_level() -> u32 {
    Condition::Venom.ticks()
}

/// A multiply, so shading survives; far enough off white not to read as the
/// light changing.
const VENOMOUS: Color = Color::srgb(0.58, 1.0, 0.55);

#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Envenom {
    pub target: Entity,
    /// Damage per tick. Zero is ignored.
    pub level: u8,
}

/// Doses at or below this level are turned away entirely; above it they land
/// in full. Written by protectors (a blessing today), read only here.
#[derive(Component, Debug, Clone, Copy)]
pub struct Ward(pub u8);

/// The venom level a creature's attack carries, for anything deciding whether
/// to ward in advance (`duty::ward_themselves`). Not read by [`envenom`]; keep
/// it equal to the level the creature bites with (e.g. `fauna::worm::WORM_VENOM`).
#[derive(Component, Debug, Clone, Copy)]
pub struct Venomous(pub u8);

/// Rigs that read it tint; one that does not just shows no colour. See
/// `memao::animate`.
#[derive(Component, Debug, Clone, Copy)]
pub struct Tinted(pub Color);

/// On a body that tints its own layers (a rig, see `memao::animate`), so
/// [`wash`] leaves its sprite alone.
#[derive(Component, Debug, Default)]
pub struct OwnColour;

/// A short, deeper wash of colour for one beat of an ailment. Read by plain
/// sprites and rigs alike through [`Flare::over`].
#[derive(Component, Debug)]
pub struct Flare {
    colour: Color,
    life: Timer,
}

impl Flare {
    fn new(colour: Color, seconds: f32) -> Self {
        Self {
            colour,
            life: Timer::from_seconds(seconds, TimerMode::Once),
        }
    }

    /// Full for most of its life, then eased off rather than switched off, so
    /// it lasts the whole burst (same shape as `ui::floater::fading`).
    fn strength(&self) -> f32 {
        const HOLDS: f32 = 0.65;
        let gone = self.life.fraction();
        match gone < HOLDS {
            true => 1.0,
            false => ((1.0 - gone) / (1.0 - HOLDS)).clamp(0.0, 1.0),
        }
    }

    /// `standing` is the tint already on the body, [`Color::WHITE`] for none.
    pub fn over(&self, standing: Color) -> Color {
        mix(standing, self.colour, self.strength())
    }
}

/// Mixed in sRGB on purpose: both colours are multipliers over art, not
/// lights, and halfway should look halfway.
fn mix(from: Color, to: Color, part: f32) -> Color {
    let (from, to) = (from.to_srgba(), to.to_srgba());
    let part = part.clamp(0.0, 1.0);
    // Weighted form so the ends are exactly `from` and `to`.
    let lerp = |a: f32, b: f32| a * (1.0 - part) + b * part;
    Color::srgba(
        lerp(from.red, to.red),
        lerp(from.green, to.green),
        lerp(from.blue, to.blue),
        lerp(from.alpha, to.alpha),
    )
}

#[derive(Component, Debug)]
struct Motes {
    step: usize,
    frame: Timer,
}

/// `pub(crate)` only because [`envenom`] is, and other modules order against it.
#[derive(Resource)]
pub(crate) struct MoteArt {
    sheet: Handle<Image>,
    grid: Handle<TextureAtlasLayout>,
}

pub struct AilmentPlugin;

impl Plugin for AilmentPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Envenom>()
            .add_systems(Startup, load_motes)
            // `envenom` before `fester` so a fresh dose is not ticked the same
            // frame; `wash` after both so a new flush draws this frame.
            .add_systems(
                Update,
                (
                    (envenom, fester).chain().in_set(GameSet::Simulate),
                    (flicker, wash, rinse, fade)
                        .chain()
                        .in_set(GameSet::Present),
                )
                    .chain(),
            );
    }
}

fn load_motes(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut grids: ResMut<Assets<TextureAtlasLayout>>,
) {
    commands.insert_resource(MoteArt {
        sheet: assets.load(SHEET),
        grid: grids.add(TextureAtlasLayout::from_grid(
            FRAME, COLUMNS, ROWS, None, None,
        )),
    });
}

/// The flush and motes of venom going in.
pub(crate) fn arrive(commands: &mut Commands, art: Option<&MoteArt>, body: Entity) {
    burst(commands, art, body, Burst::Arriving);
}

/// Missing art must not stop a body being poisoned (see `assets/.gitignore`).
fn burst(commands: &mut Commands, art: Option<&MoteArt>, body: Entity, kind: Burst) {
    // The flush does not depend on the art, and replaces any flush running.
    commands
        .entity(body)
        .insert(Flare::new(VENOMOUS, kind.flush_seconds()));

    let Some(art) = art else {
        return;
    };
    let mote = commands
        .spawn((
            Motes {
                step: 0,
                frame: Timer::from_seconds(kind.frame_seconds(), TimerMode::Repeating),
            },
            Sprite {
                image: art.sheet.clone(),
                texture_atlas: Some(TextureAtlas {
                    layout: art.grid.clone(),
                    index: 0,
                }),
                ..default()
            },
            Transform::from_xyz(0.0, kind.over_head(), MOTE_Z)
                .with_scale(Vec3::splat(kind.scale())),
            Visibility::Inherited,
        ))
        .id();
    commands.entity(body).add_child(mote);
}

pub(crate) fn envenom(
    mut commands: Commands,
    art: Option<Res<MoteArt>>,
    mut doses: MessageReader<Envenom>,
    clock: Res<Clock>,
    bodies: Query<(Option<&Ward>, Option<&Dead>), Without<Mirrored>>,
    storeys: Query<&rareicon_world::structures::Storey>,
) {
    for dose in doses.read() {
        // Nothing aboard the ship poisons; whatever bit from below missed.
        let aboard = storeys
            .get(dose.target)
            .is_ok_and(|on| *on == rareicon_world::structures::Storey::ABOARD);
        if dose.level == 0 || aboard {
            continue;
        }
        let Ok((ward, dead)) = bodies.get(dose.target) else {
            continue;
        };
        if dead.is_some() {
            continue;
        }
        if ward.is_some_and(|ward| dose.level <= ward.0) {
            continue;
        }

        let (level, now) = (dose.level, clock.0);
        commands
            .entity(dose.target)
            .entry::<Afflicted>()
            .or_default()
            .and_modify(move |mut afflicted| afflicted.dose(Condition::Venom, level, now));
        arrive(&mut commands, art.as_deref(), dose.target);
    }
}

/// Ticks every condition on the bodies this end keeps, by the rule the
/// server keeps them by. A body the server keeps is only drawn: its ticks
/// flush it, and what they take and when it ends come from the server.
fn fester(
    clock: Res<Clock>,
    mut was: Local<Option<WorldTime>>,
    mut commands: Commands,
    art: Option<Res<MoteArt>>,
    mut hurts: MessageWriter<Hurt>,
    mut bodies: Query<(Entity, &mut Afflicted, Has<Dead>, Has<Mirrored>)>,
) {
    let now = clock.0;
    let was = was.replace(now).unwrap_or(now);
    if !Condition::any_due(was, now) {
        return;
    }
    for (who, mut afflicted, dead, mirrored) in &mut bodies {
        if mirrored {
            if afflicted.ticked(Condition::Venom, was, now) > 0 {
                burst(&mut commands, art.as_deref(), who, Burst::Ticking);
            }
            continue;
        }
        // Components come off a corpse so it reads as dead, not dead and poisoned.
        if dead {
            commands.entity(who).remove::<Afflicted>();
            continue;
        }
        let amount = afflicted.taken(was, now);
        if amount > 0 {
            hurts.write(Hurt {
                target: who,
                amount,
                // Venom is the world by the time it works; its source may be dead.
                from: None,
                guarded: false,
                soaked: true,
            });
        }
        if afflicted.ticked(Condition::Venom, was, now) > 0 {
            burst(&mut commands, art.as_deref(), who, Burst::Ticking);
        }
        let mut left = *afflicted;
        if left.shed(now) {
            commands.entity(who).remove::<Afflicted>();
        } else if left != *afflicted {
            *afflicted = left;
        }
    }
}

/// Bodies with [`OwnColour`] are left to their rig.
fn wash(
    mut commands: Commands,
    mut bodies: Query<
        (
            Entity,
            &mut Sprite,
            Option<&Tinted>,
            Option<&Flare>,
            Has<Washed>,
        ),
        (Or<(With<Tinted>, With<Flare>)>, Without<OwnColour>),
    >,
) {
    for (who, mut sprite, tint, flare, washed) in &mut bodies {
        let standing = tint.map_or(Color::WHITE, |tint| tint.0);
        let color = flare.map_or(standing, |flare| flare.over(standing));
        if sprite.color != color {
            sprite.color = color;
        }
        if !washed {
            commands.entity(who).insert(Washed);
        }
    }
}

/// A body whose ailment ran out no longer matches `wash`'s query, so this marks
/// what [`rinse`] must restore.
#[derive(Component, Debug, Default)]
struct Washed;

fn rinse(
    mut commands: Commands,
    mut bodies: Query<(Entity, &mut Sprite), (With<Washed>, Without<Tinted>, Without<Flare>)>,
) {
    for (who, mut sprite) in &mut bodies {
        sprite.color = Color::WHITE;
        commands.entity(who).remove::<Washed>();
    }
}

/// Separate from [`wash`] because rigs read flushes too and nothing else would
/// run theirs down.
fn fade(time: Res<Time>, mut commands: Commands, mut flares: Query<(Entity, &mut Flare)>) {
    for (who, mut flare) in &mut flares {
        if flare.life.tick(time.delta()).is_finished() {
            commands.entity(who).remove::<Flare>();
        }
    }
}

fn flicker(
    time: Res<Time>,
    mut commands: Commands,
    mut bursts: Query<(Entity, &mut Motes, &mut Sprite)>,
) {
    for (entity, mut motes, mut sprite) in &mut bursts {
        if !motes.frame.tick(time.delta()).is_finished() {
            continue;
        }
        motes.step += 1;
        if motes.step >= MOTE_FRAMES {
            commands.entity(entity).despawn();
            continue;
        }
        if let Some(atlas) = sprite.texture_atlas.as_mut() {
            atlas.index = motes.step;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No mote art: the rules do not need it.
    fn arena() -> (App, Entity) {
        let mut app = App::new();
        // No `TimePlugin`: it would overwrite each step with the wall clock.
        app.init_resource::<Time>()
            .insert_resource(begun())
            .add_message::<Envenom>()
            .add_message::<Hurt>()
            .add_systems(Update, (envenom, fester).chain());
        let body = app.world_mut().spawn_empty().id();
        (app, body)
    }

    /// Replaces the clock rather than advancing it, so each frame's delta is
    /// exactly `seconds`.
    fn step(app: &mut App, seconds: f32) {
        let mut clock = Time::default();
        clock.advance_by(std::time::Duration::from_secs_f32(seconds));
        *app.world_mut().resource_mut::<Time>() = clock;
        app.world_mut().resource_mut::<Clock>().0.elapsed += f64::from(seconds);
        app.update();
    }

    /// Half a tick in, so no step lands on a mark exactly.
    fn begun() -> Clock {
        Clock(WorldTime {
            elapsed: f64::from(tick_seconds()) / 2.0,
        })
    }

    fn venom(app: &App, body: Entity) -> Option<rareicon_world::status::Course> {
        app.world()
            .get::<Afflicted>(body)
            .and_then(|afflicted| afflicted.course(Condition::Venom))
    }

    fn poisoned(app: &App, body: Entity) -> bool {
        venom(app, body).is_some()
    }

    fn dose(app: &mut App, target: Entity, level: u8) {
        app.world_mut().write_message(Envenom { target, level });
        step(app, 0.0);
    }

    fn wait(app: &mut App, seconds: f32) {
        step(app, seconds);
    }

    fn painted() -> (App, Entity) {
        let mut app = App::new();
        app.init_resource::<Time>()
            .insert_resource(begun())
            .add_message::<Envenom>()
            .add_message::<Hurt>()
            .add_systems(Update, (envenom, fester, wash, rinse, fade).chain());
        let body = app.world_mut().spawn(Sprite::default()).id();
        (app, body)
    }

    fn drawn_in(app: &App, body: Entity) -> Srgba {
        app.world().get::<Sprite>(body).unwrap().color.to_srgba()
    }

    fn flaring(app: &App, body: Entity) -> bool {
        app.world().get::<Flare>(body).is_some()
    }

    #[test]
    fn a_flush_is_the_body_gone_green_and_then_back() {
        let flare = Flare::new(VENOMOUS, Burst::Arriving.flush_seconds());
        assert_eq!(flare.over(Color::WHITE).to_srgba(), VENOMOUS.to_srgba());

        // Green rather than merely darker, or it reads as a passing shadow.
        let green = VENOMOUS.to_srgba();
        assert!(green.green > green.red && green.green > green.blue);
    }

    #[test]
    fn a_flush_is_on_for_the_burst_it_belongs_to() {
        for kind in [Burst::Arriving, Burst::Ticking] {
            let burst = kind.frame_seconds() * MOTE_FRAMES as f32;
            assert_eq!(kind.flush_seconds(), burst, "{kind:?}");
        }
        assert!(Burst::Arriving.flush_seconds() > Burst::Ticking.flush_seconds());
    }

    #[test]
    fn a_flush_holds_through_its_burst_and_then_lets_go() {
        let life = Burst::Arriving.flush_seconds();
        let mut flare = Flare::new(VENOMOUS, life);
        assert_eq!(flare.strength(), 1.0);

        flare
            .life
            .tick(std::time::Duration::from_secs_f32(life * 0.5));
        assert_eq!(flare.strength(), 1.0, "it faded during its own burst");

        flare
            .life
            .tick(std::time::Duration::from_secs_f32(life * 0.35));
        let tail = flare.strength();
        assert!(tail < 1.0 && tail > 0.0, "{tail}");

        flare.life.tick(std::time::Duration::from_secs_f32(life));
        assert_eq!(flare.strength(), 0.0);
    }

    #[test]
    fn venom_landing_flushes_the_body_it_lands_on() {
        let (mut app, body) = painted();
        dose(&mut app, body, 2);

        assert!(flaring(&app, body), "nothing flushed");
        let now = drawn_in(&app, body);
        assert_eq!(now, VENOMOUS.to_srgba(), "the flush is not on the body");
    }

    #[test]
    fn a_body_goes_back_to_its_own_colour_between_the_beats() {
        let (mut app, body) = painted();
        dose(&mut app, body, 2);
        wait(&mut app, Burst::Arriving.flush_seconds());
        wait(&mut app, 0.0);

        assert!(!flaring(&app, body), "the flush never let go");
        assert_eq!(
            drawn_in(&app, body),
            Color::WHITE.to_srgba(),
            "a poisoned body is still being held green"
        );
        assert!(poisoned(&app, body), "the venom left with the colour");
        assert!(
            app.world().get::<Tinted>(body).is_none(),
            "poison is still asking for a standing tint"
        );
    }

    #[test]
    fn every_tick_flushes_the_body_again() {
        let (mut app, body) = painted();
        dose(&mut app, body, 2);
        wait(&mut app, Burst::Arriving.flush_seconds());
        wait(&mut app, 0.0);
        assert!(!flaring(&app, body));

        // A frame at a time: one tick-long frame would raise and spend the
        // flush before it could be seen.
        let mut waited = 0.0;
        while !flaring(&app, body) && waited < tick_seconds() * 2.0 {
            wait(&mut app, 0.05);
            waited += 0.05;
        }
        assert!(flaring(&app, body), "a tick passed without a flush");
        assert_eq!(drawn_in(&app, body), VENOMOUS.to_srgba());
    }

    #[test]
    fn a_body_that_is_done_being_poisoned_gets_its_own_colour_back() {
        let (mut app, body) = painted();
        dose(&mut app, body, 1);
        for _ in 0..ticks_per_level() {
            wait(&mut app, tick_seconds());
        }
        wait(&mut app, Burst::Arriving.flush_seconds());
        wait(&mut app, 0.0);

        assert!(!poisoned(&app, body));
        assert_eq!(
            drawn_in(&app, body),
            Color::WHITE.to_srgba(),
            "a slime left green for good"
        );
    }

    #[test]
    fn a_body_with_a_rig_of_its_own_is_left_to_it() {
        let (mut app, _) = painted();
        let rigged = app.world_mut().spawn((Sprite::default(), OwnColour)).id();
        dose(&mut app, rigged, 2);

        // The flush is still raised for the rig to read.
        assert!(flaring(&app, rigged), "a rig gets no flush to read");
        assert_eq!(drawn_in(&app, rigged), Color::WHITE.to_srgba());

        wait(&mut app, Burst::Arriving.flush_seconds());
        assert!(!flaring(&app, rigged), "the rig's flush never ended");
    }

    #[test]
    fn a_flush_arrives_without_the_mote_art() {
        let (mut app, body) = painted();
        assert!(app.world().get_resource::<MoteArt>().is_none());
        dose(&mut app, body, 3);
        assert!(flaring(&app, body));
    }

    #[test]
    fn a_dose_wears_off_on_its_own() {
        let (mut app, body) = arena();
        dose(&mut app, body, 1);
        assert!(poisoned(&app, body));
        assert!(
            app.world().get::<Flare>(body).is_some(),
            "nothing about the body said the venom went in"
        );

        for _ in 0..ticks_per_level() - 1 {
            wait(&mut app, tick_seconds());
            assert!(poisoned(&app, body));
        }
        wait(&mut app, tick_seconds());
        assert!(!poisoned(&app, body), "level one had to be cured");
        assert!(
            app.world().get::<Tinted>(body).is_none(),
            "poison is asking for a standing tint again"
        );
    }

    #[test]
    fn every_tick_asks_for_the_level_in_damage_past_the_guard() {
        let (mut app, body) = arena();
        dose(&mut app, body, 3);
        wait(&mut app, tick_seconds());

        let asked: Vec<Hurt> = app
            .world_mut()
            .resource_mut::<Messages<Hurt>>()
            .drain()
            .collect();
        assert_eq!(asked.len(), 1, "one tick, {} blows", asked.len());
        assert_eq!(asked[0].amount, 3 * crate::actor::stats::SCALE);
        assert!(
            !asked[0].guarded,
            "a tick raised a guard, which is armour made of poison"
        );
    }

    #[test]
    fn a_second_dose_refreshes_rather_than_stacks() {
        let (mut app, body) = arena();
        dose(&mut app, body, 1);
        wait(&mut app, tick_seconds() * 4.0);

        dose(&mut app, body, 2);
        assert_eq!(venom(&app, body).expect("still poisoned").level, 2);
        let now = app.world().resource::<Clock>().0;
        let left = app.world().get::<Afflicted>(body).unwrap();
        assert_eq!(left.left(Condition::Venom, now), ticks_per_level());

        dose(&mut app, body, 1);
        assert_eq!(venom(&app, body).unwrap().level, 2);
    }

    #[test]
    fn nothing_festers_in_a_corpse() {
        let (mut app, body) = arena();
        dose(&mut app, body, 2);
        app.world_mut().entity_mut(body).insert(Dead);
        wait(&mut app, tick_seconds());

        assert!(!poisoned(&app, body));
        assert!(app.world().get::<Tinted>(body).is_none());
        let asked = app.world().resource::<Messages<Hurt>>().len();
        assert_eq!(asked, 0, "a corpse was poisoned for {asked} more");
    }

    #[test]
    fn venom_keeps_working_on_a_body_that_has_gone_out_of_sight() {
        // Hidden is not gone: only `bolt::strike` skips hidden bodies, and that
        // filter must not be copied here or burrowing would cure poison.
        let (mut app, worm) = arena();
        dose(&mut app, worm, 2);
        app.world_mut().entity_mut(worm).insert(Visibility::Hidden);

        wait(&mut app, tick_seconds() + 0.01);
        let messages = app.world().resource::<Messages<Hurt>>();
        let mut reader = messages.get_cursor();
        let landed: Vec<u32> = reader.read(messages).map(|hurt| hurt.amount).collect();

        assert_eq!(
            landed,
            vec![2 * crate::actor::stats::SCALE],
            "the venom stopped when the worm went down"
        );
        assert!(poisoned(&app, worm), "burrowing cured it");
    }

    #[test]
    fn a_tick_is_six_game_minutes_and_six_real_seconds() {
        assert!(
            (tick_seconds() - 6.0).abs() < 0.01,
            "a tick takes {} real seconds",
            tick_seconds()
        );
        assert!((6.0 * ticks_per_level() as f32 - 36.0).abs() < 0.01);
    }

    #[test]
    fn a_burst_is_shorter_than_the_gap_between_ticks() {
        for kind in [Burst::Arriving, Burst::Ticking] {
            let burst = kind.frame_seconds() * MOTE_FRAMES as f32;
            assert!(
                burst < tick_seconds(),
                "a {kind:?} burst runs {burst}s into the next tick"
            );
        }
    }

    #[test]
    fn the_arrival_reads_as_the_event_and_a_tick_as_the_aftermath() {
        assert!(Burst::Arriving.scale() > Burst::Ticking.scale());
        assert!(Burst::Arriving.frame_seconds() > Burst::Ticking.frame_seconds());
        assert!(Burst::Arriving.over_head() > Burst::Ticking.over_head());
    }

    #[test]
    fn what_is_left_counts_down_and_stops_at_nothing() {
        let (mut app, body) = arena();
        dose(&mut app, body, 1);
        step(&mut app, 0.0);

        let left = |app: &App| {
            let now = app.world().resource::<Clock>().0;
            app.world()
                .get::<Afflicted>(body)
                .unwrap()
                .left_seconds(Condition::Venom, now)
        };
        let first = left(&app);
        assert!(first > 0.0, "a fresh dose has no time left on it");

        wait(&mut app, tick_seconds());
        assert!(left(&app) < first, "the clock did not move");

        for _ in 0..ticks_per_level() {
            wait(&mut app, tick_seconds());
        }
        assert!(!poisoned(&app, body));
    }
}
