//! What the eye has before it, so that no one is put down or taken away
//! there.

use bevy::camera::primitives::{Frustum, Sphere};
use bevy::camera::visibility::VisibilityRange;
use bevy::ecs::system::SystemParam;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use crate::actors::camera::Eye;
use crate::actors::figure::Figure;
use crate::items::gear::{Clothed, Wears};
use crate::world::anchor::{Carried, CarryApp, Rebased};

/// Metres over their feet a body's middle is, and how wide about it.
const MIDDLE: f32 = 1.1;
const WIDE: f32 = 2.0;
/// Metres off past which a body is too small to be missed.
const FAR: f32 = 250.0;

#[derive(SystemParam)]
pub struct Sight<'w, 's> {
    eye: Query<'w, 's, (&'static GlobalTransform, &'static Frustum), With<Eye>>,
}

impl Sight<'_, '_> {
    /// Whether a body stood at `at` is before the eye, walls or none.
    pub fn sees(&self, at: Vec3) -> bool {
        self.eye.iter().any(|(eye, frustum)| {
            let sphere = Sphere {
                center: (at + Vec3::Y * MIDDLE).into(),
                radius: WIDE,
            };
            eye.translation().distance(at) < FAR && frustum.intersects_sphere(&sphere, false)
        })
    }
}

/// Seconds a place is waited on for the eye to leave it, before one is put
/// there by fading in.
pub const PATIENCE: f32 = 4.0;
/// Seconds one takes to fade in, and at most waits for what it wears.
const OVER: f32 = 1.5;
const DRESSES: f32 = 6.0;
/// Metres the fade's range is across, and the step it is taken in: wide, so a
/// body is all faded alike, and few different, as each is kept for good.
const ACROSS: f32 = 64.0;
const STEP: f32 = 4.0;

/// On one coming into being before the eye: faded in where it is, or out and
/// in again where it goes.
#[derive(Component)]
pub struct Comes {
    shown: f32,
    waited: f32,
    to: Option<(Vec3, f32)>,
}

impl Comes {
    /// To be spawned with: hidden until what it wears is in.
    pub fn here() -> impl Bundle {
        let comes = Self {
            shown: 0.0,
            waited: 0.0,
            to: None,
        };
        (comes, Visibility::Hidden)
    }

    /// Out from where it is and in at `at`, facing `yaw`.
    pub fn there(at: Vec3, yaw: f32) -> Self {
        Self {
            shown: 1.0,
            waited: DRESSES,
            to: Some((at, yaw)),
        }
    }
}

impl Carried for Comes {
    fn carry(&mut self, by: &Rebased) {
        if let Some((at, yaw)) = &mut self.to {
            at.carry(by);
            *yaw += by.yaw();
        }
    }
}

/// On a part of one fading, which casts no shadow: a shadow cannot fade.
#[derive(Component)]
pub struct Faint;

pub struct SightPlugin;

impl Plugin for SightPlugin {
    fn build(&self, app: &mut App) {
        app.carry::<Comes>().add_systems(Update, come);
    }
}

/// The range that draws a body `off` metres from the eye `shown` of the way.
fn faded(off: f32, shown: f32) -> VisibilityRange {
    let start = ((off - (1.0 - shown) * ACROSS) / STEP).round() * STEP;
    VisibilityRange {
        start_margin: 0.0..0.0,
        end_margin: start..start + ACROSS,
        use_aabb: false,
    }
}

type Coming<'a> = (
    Entity,
    &'a mut Comes,
    &'a mut Transform,
    &'a mut Figure,
    &'a mut Visibility,
    Has<Wears>,
    Has<Clothed>,
);

type Drawn<'a> = (
    Option<&'a VisibilityRange>,
    &'a mut Mesh3d,
    Option<Ref<'a, Visibility>>,
    Has<Faint>,
    Has<NotShadowCaster>,
);

fn come(
    mut commands: Commands,
    time: Res<Time>,
    eye: Query<&GlobalTransform, With<Eye>>,
    mut comers: Query<Coming>,
    children: Query<&Children>,
    mut meshes: Query<Drawn, Without<Comes>>,
) {
    let Ok(eye) = eye.single() else {
        return;
    };
    let dt = time.delta_secs();
    for (entity, mut comes, mut at, mut figure, mut visibility, wears, clothed) in &mut comers {
        comes.waited += dt;
        if wears && !clothed && comes.waited < DRESSES {
            continue;
        }
        comes.shown += dt / OVER * if comes.to.is_some() { -1.0 } else { 1.0 };
        if comes.shown <= 0.0
            && let Some((to, yaw)) = comes.to.take()
        {
            at.translation = to;
            (figure.yaw, figure.on) = (yaw, Some(to.y));
        }
        visibility.set_if_neq(Visibility::Inherited);
        let done = comes.shown >= 1.0 && comes.to.is_none();
        let range = faded(
            at.translation.distance(eye.translation()),
            comes.shown.clamp(0.0, 1.0),
        );
        for part in children.iter_descendants(entity) {
            let Ok((was, mut mesh, shown, faint, dark)) = meshes.get_mut(part) else {
                continue;
            };
            if faint && done {
                commands
                    .entity(part)
                    .try_remove::<(Faint, NotShadowCaster)>();
            } else if !dark && !done {
                commands.entity(part).try_insert((Faint, NotShadowCaster));
            }
            // Its pipeline is chosen again, dithered or not, only for a mesh
            // that has changed, and not while hidden (gear's levels of detail).
            if was.is_some() == done || shown.is_some_and(|shown| shown.is_changed()) {
                mesh.set_changed();
            }
            match was {
                Some(_) if done => {
                    commands.entity(part).try_remove::<VisibilityRange>();
                }
                _ if !done && was != Some(&range) => {
                    commands.entity(part).try_insert(range.clone());
                }
                _ => {}
            }
        }
        if done {
            commands.entity(entity).remove::<Comes>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_coming_is_none_of_it_drawn_at_first_and_all_of_it_at_last() {
        for off in [3.0, 17.0, 120.0] {
            let first = faded(off, 0.0);
            assert!((first.end_margin.end - off).abs() <= STEP / 2.0);
            let last = faded(off, 1.0);
            assert!((last.end_margin.start - off).abs() <= STEP / 2.0);
        }
    }

    #[test]
    fn one_who_goes_elsewhere_fades_out_first_and_in_there_then_is_let_be() {
        let mut app = App::new();
        app.init_resource::<Time>().add_systems(Update, come);
        app.world_mut().spawn((Eye, GlobalTransform::default()));
        let to = Vec3::new(9.0, 1.0, 0.0);
        let one = app
            .world_mut()
            .spawn((Figure::default(), Comes::there(to, 1.0)))
            .id();
        let part = app
            .world_mut()
            .spawn((Mesh3d::default(), ChildOf(one)))
            .id();
        let mut step = |share: f32| {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs_f32(OVER * share));
            app.update();
            let world = app.world();
            (
                world.get::<Transform>(one).unwrap().translation,
                world.get::<VisibilityRange>(part).is_some(),
                world.get::<NotShadowCaster>(part).is_none(),
                world.get::<Comes>(one).is_some(),
            )
        };
        assert_eq!(step(0.4), (Vec3::ZERO, true, false, true));
        assert_eq!(step(0.4), (Vec3::ZERO, true, false, true));
        assert_eq!(step(0.3), (to, true, false, true));
        assert_eq!(step(1.2), (to, false, true, false));
    }
}
