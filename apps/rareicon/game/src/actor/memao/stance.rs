//! A figure in a fight is drawn on its toes: weaving across its quarry,
//! stepping into each blow and back off it. Only the rig is moved, as
//! [`super::recoil`] moves it, so where the body stands stays the
//! simulation's and online the server's; it is read off the blows every rig
//! already answers, [`Swung`] and [`Struck`], which both ends raise alike.

use bevy::prelude::*;
use rareicon_world::fight::{LUNGE, ROCK};

use super::{MemaoAnim, MemaoRig};
use crate::actor::combat::Swung;
use crate::actor::downed::Downed;
use crate::actor::player::Player;
use crate::actor::vitals::{Dead, Struck};

/// Seconds after its last blow, given or taken, that a figure keeps its guard.
const ENGAGED: f32 = 2.5;

/// Seconds to drop into the stance or straighten out of it, so neither pops.
const SETTLES: f32 = 0.3;

/// World pixels of weave either side of the line to the quarry.
const WEAVE: f32 = 2.5;
/// Radians a second: slow enough to read as footwork, not shiver.
const WEAVE_RATE: f32 = 4.4;
/// World pixels a blow pulls back past where it started. How far it steps
/// in, and how far the weight rocks forward twice a weave, are the server's
/// too: it stands a fighter back from its quarry by them, so the figure is
/// never drawn stepping into a slime.
const PULL: f32 = 1.5;
/// Seconds: in, held, back past, home; inside the slash clip's half second.
const LUNGE_IN: f32 = 0.08;
const LUNGE_HELD: f32 = 0.16;
const LUNGE_BACK: f32 = 0.32;
const LUNGE_HOME: f32 = 0.48;

/// On a body only while it has a fight to draw, so a crowd at peace costs
/// nothing.
#[derive(Component, Debug)]
pub struct Fray {
    toward: Vec2,
    left: f32,
    since_blow: f32,
    weight: f32,
    /// Squad-mates do not weave in step.
    phase: f32,
    /// What this last added to the rig, taken back before it adds again.
    drawn: Vec2,
}

impl Fray {
    pub fn guarding(&self) -> bool {
        self.left > 0.0
    }

    fn of(who: Entity, toward: Vec2) -> Self {
        Fray {
            toward,
            left: ENGAGED,
            since_blow: LUNGE_HOME,
            weight: 0.0,
            phase: (who.to_bits() & 0xffff) as f32 * 2.399,
            drawn: Vec2::ZERO,
        }
    }

    fn offset(&self, clock: f32) -> Vec2 {
        let side = self.toward.perp();
        let t = clock * WEAVE_RATE + self.phase;
        let footwork = side * t.sin() * WEAVE + self.toward * (2.0 * t).sin() * ROCK;
        footwork * self.weight + self.toward * lunge(self.since_blow)
    }
}

/// How far along the line to its quarry a blow `since` seconds old has the
/// figure: out, held, back past where it stood, and home.
fn lunge(since: f32) -> f32 {
    let ease = |from: f32, to: f32, at: f32, over: f32| {
        let k = (at / over).clamp(0.0, 1.0);
        from + (to - from) * k * k * (3.0 - 2.0 * k)
    };
    match since {
        s if s < LUNGE_IN => ease(0.0, LUNGE, s, LUNGE_IN),
        s if s < LUNGE_HELD => LUNGE,
        s if s < LUNGE_BACK => ease(LUNGE, -PULL, s - LUNGE_HELD, LUNGE_BACK - LUNGE_HELD),
        s if s < LUNGE_HOME => ease(-PULL, 0.0, s - LUNGE_BACK, LUNGE_HOME - LUNGE_BACK),
        _ => 0.0,
    }
}

type Fighters<'w, 's> = Query<
    'w,
    's,
    (&'static GlobalTransform, Option<&'static mut Fray>),
    (With<MemaoAnim>, Without<Player>),
>;

pub(super) fn engage(
    mut commands: Commands,
    mut swings: MessageReader<Swung>,
    mut blows: MessageReader<Struck>,
    mut fighters: Fighters,
    at: Query<&GlobalTransform>,
) {
    let mut joined = |who: Entity, toward: Vec2, swung: bool, fighters: &mut Fighters| {
        let Ok((_, fray)) = fighters.get_mut(who) else {
            return;
        };
        match fray {
            Some(mut fray) => {
                if toward != Vec2::ZERO {
                    fray.toward = toward;
                }
                fray.left = ENGAGED;
                if swung {
                    fray.since_blow = 0.0;
                }
            }
            None => {
                let mut fray = Fray::of(who, toward);
                if swung {
                    fray.since_blow = 0.0;
                }
                commands.entity(who).try_insert(fray);
            }
        }
    };
    for swung in swings.read() {
        joined(
            swung.who,
            swung.toward.normalize_or_zero(),
            true,
            &mut fighters,
        );
    }
    for blow in blows.read() {
        // Online the server names nobody; the figure then keeps the line it had.
        let toward = blow
            .from
            .and_then(|from| at.get(from).ok())
            .zip(fighters.get(blow.who).ok())
            .and_then(|(from, (here, _))| {
                (from.translation().truncate() - here.translation().truncate()).try_normalize()
            })
            .unwrap_or(Vec2::ZERO);
        joined(blow.who, toward, false, &mut fighters);
    }
}

pub(super) fn sway(
    mut commands: Commands,
    time: Res<Time>,
    mut bodies: Query<(Entity, &mut Fray, &Children, Has<Dead>, Has<Downed>)>,
    mut rigs: Query<&mut Transform, With<MemaoRig>>,
) {
    let delta = time.delta_secs();
    let clock = time.elapsed_secs();
    for (who, mut fray, children, dead, downed) in &mut bodies {
        fray.left = match dead || downed {
            true => 0.0,
            false => fray.left - delta,
        };
        fray.since_blow += delta;
        let aim = if fray.guarding() { 1.0 } else { 0.0 };
        fray.weight = match aim > fray.weight {
            true => (fray.weight + delta / SETTLES).min(aim),
            false => (fray.weight - delta / SETTLES).max(aim),
        };
        let still = fray.weight == 0.0 && fray.since_blow >= LUNGE_HOME;
        let now = match still {
            true => Vec2::ZERO,
            false => fray.offset(clock),
        };
        for child in children.iter() {
            let Ok(mut drawn) = rigs.get_mut(child) else {
                continue;
            };
            let at = drawn.translation.truncate() - fray.drawn + now;
            if drawn.translation.truncate() != at {
                drawn.translation.x = at.x;
                drawn.translation.y = at.y;
            }
        }
        fray.drawn = now;
        if still && !fray.guarding() {
            commands.entity(who).try_remove::<Fray>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rigged(app: &mut App) -> (Entity, Entity) {
        let body = app
            .world_mut()
            .spawn((MemaoAnim::default(), GlobalTransform::default()))
            .id();
        let rig = app
            .world_mut()
            .spawn((MemaoRig, Transform::default(), ChildOf(body)))
            .id();
        (body, rig)
    }

    fn step(app: &mut App, seconds: f32) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(seconds));
        app.update();
    }

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_message::<Swung>()
            .add_message::<Struck>()
            .add_systems(Update, (engage, sway).chain());
        app
    }

    /// A blow steps in along the line to its quarry, then back past where it
    /// stood; the body is never moved.
    #[test]
    fn a_blow_steps_in_and_pulls_back() {
        assert!(lunge(LUNGE_IN) > LUNGE * 0.99);
        assert!(lunge(LUNGE_BACK) < 0.0);
        assert_eq!(lunge(LUNGE_HOME), 0.0);
    }

    /// Weaving while it fights, and drawn back where it stands once the fight
    /// has gone quiet, with nothing left on it.
    #[test]
    fn a_fighter_weaves_and_settles_when_the_fight_is_over() {
        let mut app = app();
        let (body, rig) = rigged(&mut app);
        app.world_mut().write_message(Swung {
            who: body,
            toward: Vec2::X,
        });
        step(&mut app, 0.0);
        let mut moved = false;
        for _ in 0..40 {
            step(&mut app, 0.05);
            moved |= app.world().get::<Transform>(rig).unwrap().translation != Vec3::ZERO;
        }
        assert!(moved, "it never left its spot");
        assert!(app.world().get::<Fray>(body).is_some());

        for _ in 0..80 {
            step(&mut app, 0.05);
        }
        assert!(app.world().get::<Fray>(body).is_none());
        assert_eq!(
            app.world().get::<Transform>(rig).unwrap().translation,
            Vec3::ZERO
        );
        assert_eq!(
            app.world()
                .get::<GlobalTransform>(body)
                .unwrap()
                .translation(),
            Vec3::ZERO
        );
    }

    /// A blow taken mid-fight, or a second one mid-recoil, leaves the rig
    /// home once the fight is over.
    #[test]
    fn a_struck_fighter_is_drawn_home_when_it_is_over() {
        use super::super::{Facing, recoil};

        let mut app = App::new();
        app.init_resource::<Time>()
            .add_message::<Swung>()
            .add_message::<Struck>()
            .add_systems(
                Update,
                (recoil::jolt, recoil::come_back, engage, sway).chain(),
            );
        let (body, rig) = rigged(&mut app);
        app.world_mut().entity_mut(body).insert(Facing::Front);
        let striker = app
            .world_mut()
            .spawn(GlobalTransform::from_xyz(-20.0, 0.0, 0.0))
            .id();
        let strike = |app: &mut App| {
            app.world_mut().write_message(Struck {
                who: body,
                from: Some(striker),
                amount: 5,
            });
        };

        app.world_mut().write_message(Swung {
            who: body,
            toward: Vec2::X,
        });
        step(&mut app, 0.0);
        for _ in 0..10 {
            step(&mut app, 0.05);
        }
        strike(&mut app);
        step(&mut app, 0.05);
        step(&mut app, 0.05);
        strike(&mut app);
        for _ in 0..100 {
            step(&mut app, 0.05);
        }
        assert!(app.world().get::<Fray>(body).is_none());
        let home = app.world().get::<Transform>(rig).unwrap().translation;
        assert!(home.truncate().length() < 1e-4, "left at {home}");
    }

    /// Our own figure goes where its keys put it, stance or no.
    #[test]
    fn the_player_is_left_alone() {
        let mut app = app();
        let (body, _) = rigged(&mut app);
        app.world_mut().entity_mut(body).insert(Player);
        app.world_mut().write_message(Swung {
            who: body,
            toward: Vec2::X,
        });
        step(&mut app, 0.0);
        assert!(app.world().get::<Fray>(body).is_none());
    }
}
