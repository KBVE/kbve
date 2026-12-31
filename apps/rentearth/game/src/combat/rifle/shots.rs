//! A rifle's shots as they are seen (`impacts`): the line and bursts each is
//! laid down as are taken up before they are drawn, and shown as a flash, a
//! tracer and what it strikes up.

use bevy::prelude::*;

use super::super::{Brief, Look, RANGE};
use crate::actors::figure::Figure;
use crate::actors::people::Player;
use crate::actors::vitals::Vitals;
use crate::combat::hostile::{Hostile, Struck};
use crate::combat::weapons::impacts::{BULLET, Drawn, Effect, Landed, Struckable, Surface};

/// Metres a shot's own end and what it struck it with may be apart.
const SAME: f32 = 0.05;
/// Metres the player may have stepped since striking.
const STEPPED: f32 = 0.6;

pub struct ShotsPlugin;

impl Plugin for ShotsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, (seen, bashed).before(Drawn));
    }
}

type Told = (
    Entity,
    &'static Struck,
    &'static Vitals,
    Has<Hostile>,
    &'static GlobalTransform,
);

#[allow(clippy::too_many_arguments)]
fn seen(
    mut commands: Commands,
    look: Option<Res<Look>>,
    laid: Query<(Entity, &Mesh3d, &Transform), Added<Brief>>,
    player: Query<&Figure, With<Player>>,
    struck: Query<Told, Changed<Struck>>,
    met: Struckable,
    mut effects: MessageWriter<Effect>,
    mut landed: MessageWriter<Landed>,
    mut felled: Local<Option<Entity>>,
) {
    let Some(look) = look else {
        return;
    };
    // The player's own is the one laid the frame theirs was fired.
    let mut fired = player.iter().any(|figure| figure.fired == 0.0);
    for (part, mesh, at) in &laid {
        commands.entity(part).despawn();
        if mesh.0 != look.line {
            continue;
        }
        let way = at.forward();
        let far = at.scale.z;
        let from = at.translation - *way * far * 0.5;
        let mut to = at.translation + *way * far * 0.5;
        effects.write(Effect::Fired {
            at: from,
            way: *way,
            hot: BULLET,
            size: 1.0,
        });
        let told = struck
            .iter()
            .find(|(_, struck, ..)| struck.from.distance(from) < SAME);
        match told {
            Some((entity, _, vitals, metal, _)) => {
                effects.write(Effect::Met {
                    at: to,
                    off: -*way,
                    on: match metal {
                        true => Surface::Metal,
                        false => Surface::Flesh,
                    },
                    size: 1.0,
                });
                let dead = vitals.health.now <= 0.0;
                if std::mem::take(&mut fired) {
                    landed.write(Landed {
                        at: None,
                        felled: dead && *felled != Some(entity),
                    });
                    *felled = dead.then_some(entity);
                }
            }
            None if far < RANGE - 1.0 => {
                if let Some((at, off, on)) = met.met(from, to) {
                    to = at;
                    effects.write(Effect::Met {
                        at,
                        off,
                        on,
                        size: 1.0,
                    });
                }
            }
            None => {}
        }
        effects.write(Effect::Traced {
            from,
            to,
            hot: BULLET,
        });
    }
}

/// A strike with the weapon that lands, marked as a shot is.
fn bashed(
    player: Query<(&Figure, &Transform), With<Player>>,
    struck: Query<Told, Changed<Struck>>,
    mut effects: MessageWriter<Effect>,
    mut landed: MessageWriter<Landed>,
) {
    let Ok((figure, at)) = player.single() else {
        return;
    };
    let since = figure.bashed - crate::actors::figure::BASH_LANDS;
    if !(0.0..0.2).contains(&since) {
        return;
    }
    for (_, struck, vitals, metal, place) in &struck {
        if struck.from.distance(at.translation) > STEPPED {
            continue;
        }
        let mark = place.translation() + Vec3::Y;
        let off = (at.translation - place.translation()).with_y(0.3);
        effects.write(Effect::Met {
            at: mark + off.normalize_or(Vec3::Y) * 0.4,
            off,
            on: match metal {
                true => Surface::Metal,
                false => Surface::Flesh,
            },
            size: 1.0,
        });
        landed.write(Landed {
            at: None,
            felled: vitals.health.now <= 0.0,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shot laid down as the rifle does, at a drone left with `health`.
    fn shot(health: f32) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<Effect>()
            .add_message::<Landed>()
            .insert_resource(Look {
                line: Handle::Uuid(bevy::asset::uuid::Uuid::from_u128(1), Default::default()),
                burst: Handle::Uuid(bevy::asset::uuid::Uuid::from_u128(2), Default::default()),
                glow: Handle::default(),
            })
            .add_systems(PostUpdate, seen);
        let look = app.world().resource::<Look>();
        let (line, burst) = (look.line.clone(), look.burst.clone());
        let from = Vec3::new(3.0, 2.0, 1.0);
        let to = from + Vec3::NEG_Z * 20.0;
        app.world_mut().spawn((
            Player,
            Figure {
                fired: 0.0,
                ..default()
            },
        ));
        let (_, mut vitals) = Vitals::creature("rogue-drone").unwrap();
        vitals.health.now = health;
        app.world_mut().spawn((
            vitals,
            Struck { from },
            GlobalTransform::from_translation(to),
        ));
        app.world_mut().spawn((
            Brief(1.0),
            Mesh3d(line),
            Transform::from_translation(from.midpoint(to))
                .looking_to(Vec3::NEG_Z, Vec3::Y)
                .with_scale(Vec3::new(1.0, 1.0, 20.0)),
        ));
        app.world_mut()
            .spawn((Brief(1.0), Mesh3d(burst), Transform::from_translation(to)));
        app.update();
        app
    }

    fn told<M: Message + Clone>(app: &App) -> Vec<M> {
        let all = app.world().resource::<Messages<M>>();
        all.get_cursor().read(all).cloned().collect()
    }

    #[test]
    fn a_shot_is_shown_by_its_effects_and_not_as_it_was_laid() {
        let mut app = shot(10.0);
        let left = app.world_mut().query::<&Brief>().iter(app.world()).count();
        assert_eq!(left, 0);
        let effects = told::<Effect>(&app);
        assert_eq!(effects.len(), 3, "{effects:?}");
        assert!(effects.iter().any(|effect| matches!(
            effect,
            Effect::Traced { from, .. } if from.distance(Vec3::new(3.0, 2.0, 1.0)) < 1e-3
        )));
    }

    #[test]
    fn a_shot_that_lands_is_marked_and_one_that_fells_marked_so() {
        for (health, felled) in [(10.0, false), (0.0, true)] {
            assert_eq!(
                told::<Landed>(&shot(health)),
                vec![Landed { at: None, felled }]
            );
        }
    }
}
