//! Every beast in npcdb, in every clip and facing.

use crate::iso::Sprite;
use bevy::prelude::*;
use rareicon_world::art::{Compass, Motion, Play};

use crate::actor::fauna::art::Rig;
use crate::actor::fauna::{Clip, Playing, bird, dragon, slime, turtle, worm};
use crate::actor::shadow::{ShadowArt, ShadowMaterial};
// Still asked for here by the wings that took it from this one.
use crate::museum::{Beside, Exhibit, Hall, Shown, Wing, paced, plinth};

pub struct BeastsPlugin;

impl Plugin for BeastsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (raise, show, pose.before(crate::actor::fauna::animate)).run_if(crate::museum::open),
        );
    }
}

/// Which of `fauna`'s drawings a beast is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Beast {
    Slime(slime::Kind),
    Bird(bird::Species),
    Turtle,
    Worm,
    Dragon,
}

impl Beast {
    fn slug(self) -> &'static str {
        match self {
            Beast::Slime(kind) => kind.slug(),
            Beast::Bird(species) => species.slug(),
            Beast::Turtle => "box-turtle",
            Beast::Worm => "garden-worm",
            Beast::Dragon => "dragon",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Beast::Slime(kind) => kind.name(),
            Beast::Bird(species) => species.name(),
            Beast::Turtle => "Box Turtle",
            Beast::Worm => "Garden Worm",
            Beast::Dragon => "Dragon",
        }
    }

    fn rig(self) -> Rig {
        Rig::of(self.slug())
    }

    fn sheet(self) -> String {
        match self {
            Beast::Dragon => dragon::MODEL.to_string(),
            _ => self.rig().sheets().join(", "),
        }
    }
}

/// Every beast `fauna` draws, west to east.
fn beasts() -> Vec<Beast> {
    slime::KINDS
        .into_iter()
        .map(Beast::Slime)
        .chain(bird::SPECIES.into_iter().map(Beast::Bird))
        .chain([Beast::Turtle, Beast::Worm, Beast::Dragon])
        .collect()
}

/// The points `rig` is drawn facing, mirrored ones too, clockwise from south.
fn facings(rig: &Rig) -> Vec<Compass> {
    Compass::EVERY
        .into_iter()
        .filter(|point| {
            rig.art()
                .clips
                .iter()
                .any(|clip| clip.facing(*point).is_some())
        })
        .collect()
}

fn named(motion: Motion) -> String {
    format!("{motion:?}").to_lowercase()
}

/// `motion` drawn nearest `point`, as a row of the atlas the rig is laid in,
/// and whether that is a mirror. Looped, as every clip is on a plinth.
fn cut(rig: &Rig, motion: Motion, point: Compass) -> (Clip, bool) {
    let cell = rig
        .art()
        .placed(motion, rig.drawn(motion, point))
        .expect("nearest names a point it draws");
    let clip = Clip {
        row: cell.row,
        ..rig.timed(motion)
    };
    let play = match clip.play {
        Play::Once => Play::Loop,
        play => play,
    };
    (Clip { play, ..clip }, cell.flip)
}

/// What a plinth's beast is drawn as, in the order [`Shown`] counts them.
#[derive(Component)]
struct Drawn {
    beast: Beast,
    rig: Rig,
    motions: Vec<Motion>,
    facings: Vec<Compass>,
    /// Seconds into the clip, for the dragon, whose clock is its model's.
    since: f32,
}

impl Drawn {
    fn of(beast: Beast) -> Self {
        let rig = beast.rig();
        Drawn {
            beast,
            rig,
            motions: rig.motions().collect(),
            facings: facings(&rig),
            since: 0.0,
        }
    }

    fn at(&self, shown: &Shown) -> Option<(Motion, Compass)> {
        Some((
            *self.motions.get(shown.clip)?,
            *self.facings.get(usize::from(shown.facing))?,
        ))
    }
}

/// Each beast as its art comes in, with the shadows the world lays under it;
/// a sheet that never loads leaves its plinth bare, as the world would have
/// none of it.
#[allow(clippy::too_many_arguments)]
fn raise(
    mut commands: Commands,
    slimes: Option<Res<slime::Slimes>>,
    flock: Option<Res<bird::Flock>>,
    turtles: Option<Res<turtle::Turtles>>,
    worms: Option<Res<worm::Worms>>,
    dragons: Option<Res<dragon::Dragons>>,
    art: Option<Res<ShadowArt>>,
    mut inks: ResMut<Assets<ShadowMaterial>>,
    standing: Query<&Exhibit>,
) {
    let art = art.as_deref();
    for (n, beast) in beasts().into_iter().enumerate() {
        if standing
            .iter()
            .any(|exhibit| exhibit.wing == Wing::Beasts && exhibit.n == n)
        {
            continue;
        }
        let at = plinth(Wing::Beasts, n);
        let body = match beast {
            Beast::Slime(kind) => match slimes.as_deref() {
                Some(slimes) => {
                    let body = commands.spawn(slime::body(slimes, kind, at, 1.0)).id();
                    commands.spawn(slime::shade(slimes, body));
                    body
                }
                None => continue,
            },
            Beast::Bird(species) => match flock.as_deref() {
                Some(flock) => {
                    let body = commands.spawn(bird::body(flock, species, at)).id();
                    commands.spawn((Hall, Beside(body), bird::shade(flock, body, at)));
                    body
                }
                None => continue,
            },
            Beast::Turtle => match turtles.as_deref() {
                Some(turtles) => {
                    let body = commands.spawn(turtle::body(turtles, at)).id();
                    turtle::shade(&mut commands, turtles, art, &mut inks, body);
                    body
                }
                None => continue,
            },
            Beast::Worm => match worms.as_deref() {
                Some(worms) => commands.spawn(worm::body(worms, at)).id(),
                None => continue,
            },
            Beast::Dragon if dragons.is_some() => {
                let body = commands.spawn(dragon::body(IVec2::ZERO, at)).id();
                if let Some(art) = art {
                    dragon::shade(&mut commands, art, body);
                }
                body
            }
            Beast::Dragon => continue,
        };
        let drawn = Drawn::of(beast);
        commands.entity(body).insert((
            Hall,
            Exhibit {
                wing: Wing::Beasts,
                n,
                name: beast.name().to_string(),
                slug: beast.slug().to_string(),
                sheet: beast.sheet(),
            },
            Shown::turning(
                drawn.facings.len() as u8,
                drawn.motions.iter().copied().map(named),
            ),
            drawn,
        ));
    }
}

/// The clip and facing [`Shown`] asks for, through the cells `fauna` plays.
fn show(mut beasts: Query<(&Drawn, &Shown, &mut Playing, &mut Sprite), Changed<Shown>>) {
    for (drawn, shown, mut playing, mut sprite) in &mut beasts {
        if drawn.beast == Beast::Dragon {
            continue;
        }
        let Some((motion, point)) = drawn.at(shown) else {
            continue;
        };
        let (clip, flip) = cut(&drawn.rig, motion, point);
        // A turn keeps its place in the clip, as a turning bird does.
        let at = playing.frame();
        playing.enter(clip, at);
        if sprite.flip_x != flip {
            sprite.flip_x = flip;
        }
    }
}

/// The dragon is a model turned and played by `dragon::live`, so it is told
/// what it is doing rather than handed a row.
fn pose(time: Res<Time>, mut dragons: Query<(&mut Drawn, &mut Shown, &mut dragon::Dragon)>) {
    for (mut drawn, mut shown, mut body) in &mut dragons {
        let Some((motion, point)) = drawn.at(&shown) else {
            continue;
        };
        let hold = drawn.rig.hold(motion);
        let lasts = drawn.rig.frames(motion) as f32 * hold;
        let ran = paced(&mut shown, time.delta(), hold).as_secs_f32();
        drawn.since = match lasts > 0.0 {
            true => (drawn.since + ran) % lasts,
            false => 0.0,
        };
        body.shown_as(motion, point, drawn.since);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_beast_fauna_draws_has_one_plinth() {
        let slugs: Vec<&str> = beasts().into_iter().map(Beast::slug).collect();
        let mut drawn: Vec<&str> = rareicon_world::sheet::SLIMES
            .iter()
            .chain(&rareicon_world::sheet::BIRDS)
            .copied()
            .chain(["box-turtle", "garden-worm", "dragon"])
            .collect();
        let mut sorted = slugs.clone();
        sorted.sort_unstable();
        drawn.sort_unstable();
        assert_eq!(sorted, drawn);
    }

    #[test]
    fn every_clip_is_named_for_its_rows_motion_and_every_facing_cuts() {
        for beast in beasts() {
            let drawn = Drawn::of(beast);
            let shown = Shown::turning(
                drawn.facings.len() as u8,
                drawn.motions.iter().copied().map(named),
            );
            assert!(!shown.clips.is_empty(), "{} plays nothing", beast.slug());
            assert!(
                drawn.facings.len() >= 4,
                "{} faces too few ways",
                beast.slug()
            );
            for (clip, motion) in shown.clips.iter().zip(drawn.rig.motions()) {
                assert_eq!(*clip, named(motion));
                for point in &drawn.facings {
                    let (cut, _) = cut(&drawn.rig, motion, *point);
                    assert!(cut.frames > 0 && cut.play != Play::Once);
                }
            }
        }
    }

    #[test]
    fn a_beast_stands_on_its_plinth_with_the_shadow_the_world_lays() {
        use crate::actor::shadow::Silhouette;
        use bevy::ecs::system::RunSystemOnce;

        let mut world = World::new();
        world.init_resource::<Assets<ShadowMaterial>>();
        world.insert_resource(ShadowArt(Handle::default()));
        world.insert_resource(turtle::Turtles::default());
        world.insert_resource(bird::Flock::default());
        world.run_system_once(raise).unwrap();

        let turtle = world
            .query::<(&Exhibit, &Children)>()
            .iter(&world)
            .find(|(exhibit, _)| exhibit.slug == "box-turtle")
            .map(|(_, children)| children.iter().collect::<Vec<_>>())
            .expect("the turtle stands with nothing under it");
        assert!(
            turtle
                .iter()
                .any(|part| world.entity(*part).contains::<Silhouette>()),
            "no silhouette laid along the ground"
        );
        assert!(
            turtle
                .iter()
                .any(|part| world.entity(*part).contains::<crate::actor::shadow::Pool>()),
            "no pool under it"
        );

        // A bird's shade is a sibling, so it is the hall's to take down.
        let birds = world
            .query::<&Exhibit>()
            .iter(&world)
            .filter(|exhibit| bird::SPECIES.iter().any(|bird| bird.slug() == exhibit.slug))
            .count();
        let shades = world
            .query_filtered::<(), (With<Hall>, Without<Exhibit>)>()
            .iter(&world)
            .count();
        assert!(birds > 0);
        assert_eq!(shades, birds);
    }
}
