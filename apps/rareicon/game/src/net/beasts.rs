//! Drawing the creatures the server keeps. The offline spawn is called with
//! the replicated entity as its parent, which `net::bodies::follow_server`
//! moves, so the child is never told anything. Behaviour does not run online,
//! so each rig reads its facing off the replicated velocity.

use bevy::prelude::*;
use mmorpg_net::Health as SentHealth;
use mmorpg_net::dim2::{Beast, Creature, Position};

use crate::GameSet;
use crate::actor::fauna::bird::{Flock, SPECIES};
use crate::actor::fauna::dragon::Dragons;
use crate::actor::fauna::slime::{KINDS, Slimes};
use crate::actor::fauna::turtle::Turtles;
use crate::actor::fauna::worm::Worms;
use crate::actor::fauna::{Roaming, bird, dragon, slime, turtle, worm};
use crate::actor::shadow::{ShadowArt, ShadowMaterial};
use crate::actor::stats::Embody;
use crate::actor::vitals::{Dead, Health, Mirrored};
use crate::net::bodies::{BarSpot, Dressed};
use crate::scenery::flora::sort_z_at;

/// What a [`Roaming`] has to be given; nothing online reads it.
const SETTLED: f32 = 4.0;

pub struct NetBeastPlugin;

impl Plugin for NetBeastPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (dress, flatten, raise_bars, lay_down_stand_ins)
                .chain()
                .in_set(GameSet::Simulate),
        )
        // Before the rigs read it, so a death is drawn on the frame it arrives.
        .add_systems(Update, follow_health.in_set(GameSet::Input));
    }
}

/// World pixels between the top of a creature and the bar over it.
const BAR_CLEARS: f32 = 4.0;

/// Gives a creature the bar a person carries, for its art's health, which is
/// the one its fights are kept by.
fn raise_bars(
    mut commands: Commands,
    beasts: Query<(Entity, &Beast, &Children), (With<Dressed>, Without<BarSpot>)>,
    art: Query<(), With<Health>>,
) {
    for (body, beast, children) in beasts.iter() {
        let Some(art) = children.iter().find(|child| art.contains(*child)) else {
            continue;
        };
        commands.entity(body).insert(BarSpot {
            of: art,
            over: top(beast) + BAR_CLEARS,
        });
    }
}

/// How tall the creature stands, as its pointer target is measured.
fn top(beast: &Beast) -> f32 {
    match beast.kind() {
        Creature::Bird => bird::BIRD_TOP,
        Creature::Slime => {
            let generation = rareicon_world::fauna::generation_of(beast.brood);
            slime::SLIME_TOP * rareicon_world::fauna::slime_size(generation)
        }
        Creature::Turtle => turtle::TURTLE_TOP,
        Creature::Worm => worm::top(),
        Creature::Dragon => dragon::top(),
        Creature::Wolf => STAND_IN_TOP,
    }
}

/// How tall a creature with no art of its own is drawn, as a block of its
/// colour: the wolf, until it has a sheet.
const STAND_IN_TOP: f32 = 12.0;
const STAND_IN_LONG: f32 = 22.0;
const STAND_IN_FUR: Color = Color::srgb(0.42, 0.40, 0.38);
const STAND_IN_SLAIN: Color = Color::srgb(0.22, 0.20, 0.19);

/// The block a creature with no art is drawn as.
#[derive(Component)]
struct StandIn;

/// A stand-in lies flat and dark once it is dead.
fn lay_down_stand_ins(mut stand_ins: Query<(&mut crate::iso::Sprite, Has<Dead>), With<StandIn>>) {
    for (mut sprite, dead) in &mut stand_ins {
        let (fur, tall) = match dead {
            true => (STAND_IN_SLAIN, STAND_IN_TOP / 3.0),
            false => (STAND_IN_FUR, STAND_IN_TOP),
        };
        if sprite.color != fur {
            sprite.color = fur;
            sprite.custom_size = Some(Vec2::new(STAND_IN_LONG, tall));
        }
    }
}

/// Marks a creature whose art has had its own depth taken off it.
#[derive(Component)]
struct Flat;

/// Takes the depth off the art for the frames before its own `draw` runs:
/// spawned at its parent's origin, its `z` is a row of sort order on top of
/// the body's.
fn flatten(
    mut commands: Commands,
    beasts: Query<(Entity, &Children), (With<Dressed>, With<Beast>, Without<Flat>)>,
    mut art: Query<&mut Transform>,
) {
    for (entity, children) in beasts.iter() {
        for child in children.iter() {
            if let Ok(mut transform) = art.get_mut(child) {
                transform.translation.z = 0.0;
            }
        }
        commands.entity(entity).insert(Flat);
    }
}

/// Carries the server's word on a creature's health down to its art, which
/// every rig, the focus and the bar read; [`Mirrored`] keeps `vitals::strike`
/// off it. When either changed: the art spawns a frame after the body.
fn follow_health(
    mut commands: Commands,
    beasts: Query<
        (&SentHealth, &Children),
        (With<Beast>, Or<(Changed<SentHealth>, Changed<Children>)>),
    >,
    mut art: Query<(Entity, &mut Health, Has<Mirrored>, Has<Dead>)>,
) {
    for (sent, children) in beasts.iter() {
        for child in children.iter() {
            let Ok((who, mut health, mirrored, dead)) = art.get_mut(child) else {
                continue;
            };
            if !mirrored {
                commands.entity(who).insert(Mirrored);
            }
            health.set_if_neq(Health(crate::net::bodies::from_wire(
                sent.current,
                sent.max,
            )));
            match (sent.is_dead(), dead) {
                (true, false) => {
                    commands.entity(who).insert(Dead);
                }
                (false, true) => {
                    commands.entity(who).remove::<Dead>();
                }
                _ => {}
            }
        }
    }
}

/// Hangs the art on a creature the server sent.
#[allow(clippy::too_many_arguments)]
fn dress(
    mut commands: Commands,
    flock: Option<Res<Flock>>,
    slimes: Option<Res<Slimes>>,
    turtles: Option<Res<Turtles>>,
    worms: Option<Res<Worms>>,
    dragons: Option<Res<Dragons>>,
    art: Option<Res<ShadowArt>>,
    mut inks: ResMut<Assets<ShadowMaterial>>,
    arriving: Query<(Entity, &Beast, &Position), Without<Dressed>>,
) {
    for (entity, beast, at) in arriving.iter() {
        // The sheets are stitched a frame or two after startup. Until the one
        // this creature needs is there it waits, rather than being marked
        // dressed with nothing on.
        let ready = match beast.kind() {
            Creature::Bird => flock.is_some(),
            Creature::Slime => slimes.is_some(),
            Creature::Turtle => turtles.is_some(),
            Creature::Worm => worms.is_some(),
            Creature::Dragon => dragons.is_some(),
            Creature::Wolf => true,
        };
        if !ready {
            continue;
        }

        // The art goes on a child at the parent's origin, so the server's
        // position moves the whole thing and nothing has to be copied down.
        let here = Vec2::ZERO;
        let roaming = Roaming::new(here, SETTLED).born_on(beast.born);

        match beast.kind() {
            Creature::Bird => {
                let species = SPECIES[nth(&rareicon_world::sheet::BIRDS, beast)];
                bird::spawn(
                    &mut commands,
                    flock.as_deref().expect("checked above"),
                    entity,
                    species,
                    here,
                    beast.born,
                );
            }
            Creature::Slime => {
                let kind = KINDS[nth(&rareicon_world::sheet::SLIMES, beast)];
                // Drawn at the size its place in the line says: the server
                // splits a slime, and a pair drawn full-sized is two of it.
                let generation = rareicon_world::fauna::generation_of(beast.brood);
                slime::spawn(
                    &mut commands,
                    slimes.as_deref().expect("checked above"),
                    entity,
                    kind,
                    here,
                    generation,
                    rareicon_world::fauna::slime_size(generation),
                    roaming,
                );
            }
            Creature::Turtle => {
                turtle::spawn(
                    &mut commands,
                    turtles.as_deref().expect("checked above"),
                    art.as_deref(),
                    &mut inks,
                    entity,
                    here,
                    roaming,
                );
            }
            Creature::Dragon => {
                dragon::spawn(&mut commands, art.as_deref(), entity, here, roaming);
            }
            Creature::Wolf => {
                commands.spawn((
                    ChildOf(entity),
                    StandIn,
                    beast.npc.bundle(),
                    crate::iso::Sprite::from_color(
                        STAND_IN_FUR,
                        Vec2::new(STAND_IN_LONG, STAND_IN_TOP),
                    ),
                    bevy::sprite::Anchor::BOTTOM_CENTER,
                    Transform::from_translation(here.extend(0.0)),
                ));
            }
            Creature::Worm => {
                // Its own tile, because the mound's grit is hashed from it and
                // a worm drawn from the wrong tile has the wrong earth.
                worm::spawn(
                    &mut commands,
                    worms.as_deref().expect("checked above"),
                    entity,
                    beast.born,
                    here,
                );
            }
        }

        commands.entity(entity).insert((
            Dressed,
            crate::actor::player::Velocity::default(),
            Transform::from_translation(at.0.extend(sort_z_at(at.0.y))),
            // The art hangs off this and is drawn through it; without one of
            // its own every creature is bevy's B0004.
            Visibility::default(),
        ));
    }
}

/// Where a beast's row stands in the shared table its kind is drawn from,
/// which `bird::SPECIES` and `slime::KINDS` are held to the order of.
fn nth(table: &[&str], beast: &Beast) -> usize {
    let slug = beast.npc.slug();
    table
        .iter()
        .position(|row| *row == slug)
        .unwrap_or_else(|| panic!("{slug} is not drawn as its kind"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A death is the server's, and no local swing takes the art's own health
    /// down.
    #[test]
    fn a_creature_dies_when_the_server_says_so_and_not_before() {
        let mut app = App::new();
        app.add_systems(Update, follow_health);
        let body = app
            .world_mut()
            .spawn((
                Beast::grown(Creature::Worm, 0, IVec2::ZERO, 0),
                SentHealth::full(80),
            ))
            .id();
        let art = app
            .world_mut()
            .spawn((ChildOf(body), Health::new(400)))
            .id();

        app.update();
        let world = app.world();
        assert!(
            world.get::<Mirrored>(art).is_some(),
            "a local blow can still kill it"
        );
        assert!(world.get::<Dead>(art).is_none());
        assert_eq!(world.get::<Health>(art).unwrap().0.most(), 80);

        app.world_mut().get_mut::<SentHealth>(body).unwrap().current = 0;
        app.update();
        assert!(
            app.world().get::<Dead>(art).is_some(),
            "the server killed it and it lived"
        );
    }

    /// A creature carries the bar a person does, for its art's health, and the
    /// bar empties as the server takes it down. It had none, and a fight with
    /// one read only off the numbers rising from it.
    #[test]
    fn a_creature_wears_a_bar_that_follows_its_health() {
        let mut app = App::new();
        app.add_systems(
            Update,
            (
                follow_health,
                raise_bars,
                crate::net::bodies::show_bars,
                crate::net::bodies::fill_bars,
            )
                .chain(),
        );
        app.init_resource::<Time>();
        let body = app
            .world_mut()
            .spawn((
                Beast::grown(Creature::Turtle, 0, IVec2::ZERO, 0),
                SentHealth::full(80),
                Dressed,
            ))
            .id();
        let art = app.world_mut().spawn((ChildOf(body), Health::new(80))).id();
        app.update();
        app.update();

        let bars = |app: &mut App| {
            app.world_mut()
                .query::<&crate::net::bodies::Bar>()
                .iter(app.world())
                .count()
        };
        assert_eq!(bars(&mut app), 0, "no bar on a creature at peace");

        let mut fray = crate::ui::hud::Fray::default();
        fray.saw(art, 0.0);
        app.insert_resource(fray);
        app.update();

        let width = |app: &mut App| {
            let mut bars = app
                .world_mut()
                .query::<(&crate::net::bodies::Bar, &crate::iso::Sprite, &ChildOf)>();
            let found: Vec<(f32, Entity)> = bars
                .iter(app.world())
                .filter(|(bar, ..)| bar.of() == art)
                .map(|(_, drawn, hung)| (drawn.custom_size.unwrap().x, hung.parent()))
                .collect();
            assert_eq!(found.len(), 1, "one bar, for its art");
            assert_eq!(found[0].1, body, "the bar hangs off the body");
            found[0].0
        };
        let full = width(&mut app);

        app.world_mut().get_mut::<SentHealth>(body).unwrap().current = 20;
        app.update();
        let hurt = width(&mut app);
        assert!(
            hurt < full / 2.0,
            "{hurt} of {full} after losing three quarters"
        );

        app.insert_resource(crate::ui::hud::Fray::default());
        app.update();
        assert_eq!(bars(&mut app), 0, "the bar goes when the fight does");
    }

    /// A wolf has no sheet, and is drawn all the same, alive and dead.
    #[test]
    fn a_wolf_is_drawn_by_its_stand_in() {
        let mut app = App::new();
        app.init_resource::<Assets<ShadowMaterial>>()
            .add_systems(Update, (follow_health, dress, lay_down_stand_ins).chain());
        let body = app
            .world_mut()
            .spawn((
                Beast::grown(Creature::Wolf, 0, IVec2::ZERO, 1),
                Position(Vec2::ZERO),
                SentHealth::full(350),
            ))
            .id();
        app.update();
        app.update();
        let drawn = |app: &mut App| {
            let mut art = app
                .world_mut()
                .query_filtered::<(&crate::iso::Sprite, &ChildOf), With<StandIn>>();
            let (sprite, hung) = art.single(app.world()).expect("one stand-in");
            assert_eq!(hung.parent(), body);
            (sprite.color, sprite.custom_size.unwrap().y)
        };
        assert_eq!(drawn(&mut app), (STAND_IN_FUR, STAND_IN_TOP));
        app.world_mut().get_mut::<SentHealth>(body).unwrap().current = 0;
        app.update();
        let (color, tall) = drawn(&mut app);
        assert_eq!(color, STAND_IN_SLAIN);
        assert!(tall < STAND_IN_TOP, "a dead wolf stands");
    }

    /// Online the art is put down at its body's origin, so a creature named
    /// by where it was put down was always the one at the world's origin.
    #[test]
    fn a_creature_the_server_sent_is_named_by_the_tile_it_grew_on() {
        let born = IVec2::new(-31, 58);
        assert_eq!(Roaming::new(Vec2::ZERO, SETTLED).born_on(born).born(), born);
    }

    /// The server sends the roll and this end picks the drawing out of it, the
    /// same way the offline placement does. The two tables are indexed in two
    /// crates and nothing else holds them to the same answer -- a drift here
    /// is a jay online and a cardinal alone, on one tile.
    #[test]
    fn a_creature_is_the_same_one_online_as_alone() {
        let mut birds = 0;
        let mut slimes = 0;
        for y in -150..150 {
            for x in -150..150 {
                let tile = IVec2::new(x, y);
                if let Some(roll) = rareicon_world::fauna::bird_at(tile) {
                    birds += 1;
                    assert_eq!(
                        SPECIES[roll as usize % SPECIES.len()],
                        bird::bird_at(tile).expect("the world grew one"),
                        "a different bird at {tile}"
                    );
                }
                if let Some(roll) = rareicon_world::fauna::slime_at(tile) {
                    slimes += 1;
                    assert_eq!(
                        KINDS[roll as usize % KINDS.len()],
                        slime::slime_at(tile).expect("the world grew one"),
                        "a different slime at {tile}"
                    );
                }
            }
        }
        assert!(birds > 0 && slimes > 0, "{birds} birds and {slimes} slimes");
    }
}
