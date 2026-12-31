//! Damage numbers, and experience earned. Driven by [`Struck`] (the blow that
//! landed) and [`Paid`] (the work that paid), so neither source knows this
//! module exists.

use bevy::prelude::*;
use bevy::text::FontSize;
use kbve_i18n::I18n;

use crate::GameSet;
use crate::actor::player::{OVERLAY_Z, Player};
use crate::actor::vitals::Struck;
use crate::i18n::keys;
use crate::scenery::spoils::{Experience, Paid, professions};

/// Seconds on screen.
const LIFE: f32 = 0.85;

/// World units a second. Leans sideways because straight up is where the
/// poison motes burst (`ailment::OVER_HEAD`).
const RISE: f32 = 26.0;
const ASIDE: f32 = 20.0;

/// Starts clear of the motes rather than climbing out through them.
const OFFSET: f32 = 10.0;

const OFF_HEAD: f32 = 30.0;

/// World units; about two dozen screen pixels at `camera::PIXEL_ZOOM`.
const SIZE: f32 = 9.0;

/// Brighter than the health bar's red: these sit over grass and bark.
const TAKEN: Color = Color::srgb(0.98, 0.35, 0.33);
const DEALT: Color = Color::srgb(1.0, 0.86, 0.55);
/// Away from both: a gain is not a blow.
const EARNED: Color = Color::srgb(0.62, 0.88, 1.0);

#[derive(Component, Debug)]
struct Floater {
    life: Timer,
    drift: Vec2,
}

pub struct FloaterPlugin;

impl Plugin for FloaterPlugin {
    fn build(&self, app: &mut App) {
        // Chained so a number spawned this frame is placed before it is drawn.
        app.add_systems(
            Update,
            ((raise, earn), drift).chain().in_set(GameSet::Present),
        );
    }
}

fn raise(
    mut commands: Commands,
    mut landed: MessageReader<Struck>,
    bodies: Query<(&GlobalTransform, Option<&Player>)>,
) {
    for blow in landed.read() {
        // A blow the armour took whole is no number.
        if blow.amount == 0 {
            continue;
        }
        let Ok((at, player)) = bodies.get(blow.who) else {
            // Killed and despawned, or streamed out, this same frame.
            continue;
        };

        // Keyed on the entity, not random, so a body's numbers never jitter
        // and two bodies hit at once usually lean opposite ways.
        let side = match blow.who.to_bits() % 2 {
            0 => -1.0,
            _ => 1.0,
        };
        let from = at.translation().truncate() + Vec2::new(side * OFFSET, OFF_HEAD);
        let colour = match player.is_some() {
            true => TAKEN,
            false => DEALT,
        };

        commands.spawn((
            Floater {
                life: Timer::from_seconds(LIFE, TimerMode::Once),
                drift: Vec2::new(side * ASIDE, RISE),
            },
            // Points, as the bar reads them, not the pools' tenths: a bite of
            // three floated as -30. Rounded up, so a graze still shows.
            Text2d::new(format!(
                "-{}",
                blow.amount.div_ceil(crate::actor::stats::SCALE)
            )),
            TextFont {
                font_size: FontSize::Px(SIZE),
                ..default()
            },
            TextColor(colour),
            Transform::from_translation(from.extend(OVERLAY_Z + 2.0)),
        ));
    }
}

fn earn(
    mut commands: Commands,
    mut paid: MessageReader<Paid>,
    experience: Res<Experience>,
    i18n: Res<I18n>,
) {
    for pay in paid.read() {
        if pay.xp == 0 {
            continue;
        }
        let skill = professions()
            .profession(&pay.skill)
            .map_or(pay.skill.as_str(), |profession| profession.name.as_str());
        // A level is what opens the next vein or recipe, and the panel that
        // shows it is shut while the player works.
        if let Some(level) = experience.reached(&pay.skill, pay.xp) {
            commands.spawn((
                Floater {
                    life: Timer::from_seconds(LIFE * 3.0, TimerMode::Once),
                    drift: Vec2::new(0.0, RISE * 0.5),
                },
                Text2d::new(i18n.fmt(
                    keys::floater::LEVELLED,
                    &[("skill", &skill), ("level", &level)],
                )),
                TextFont {
                    font_size: FontSize::Px(SIZE),
                    ..default()
                },
                TextColor(DEALT),
                Transform::from_translation(
                    (pay.at + Vec2::Y * (OFFSET + SIZE * 1.5)).extend(OVERLAY_Z + 2.0),
                ),
            ));
        }
        commands.spawn((
            Floater {
                life: Timer::from_seconds(LIFE * 1.6, TimerMode::Once),
                drift: Vec2::new(0.0, RISE),
            },
            Text2d::new(i18n.fmt(keys::floater::EARNED, &[("xp", &pay.xp), ("skill", &skill)])),
            TextFont {
                font_size: FontSize::Px(SIZE * 0.8),
                ..default()
            },
            TextColor(EARNED),
            Transform::from_translation((pay.at + Vec2::Y * OFFSET).extend(OVERLAY_Z + 2.0)),
        ));
    }
}

fn drift(
    time: Res<Time>,
    mut commands: Commands,
    mut floaters: Query<(Entity, &mut Floater, &mut Transform, &mut TextColor)>,
) {
    let delta = time.delta_secs();
    for (entity, mut floater, mut at, mut colour) in &mut floaters {
        if floater.life.tick(time.delta()).is_finished() {
            commands.entity(entity).despawn();
            continue;
        }

        at.translation += (floater.drift * delta).extend(0.0);
        // Held at full first: a number that fades immediately is never legible.
        let gone = floater.life.fraction();
        colour.0.set_alpha(fading(gone));
    }
}

fn fading(gone: f32) -> f32 {
    const HOLDS: f32 = 0.55;
    match gone < HOLDS {
        true => 1.0,
        false => (1.0 - (gone - HOLDS) / (1.0 - HOLDS)).clamp(0.0, 1.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_legible_before_it_fades() {
        assert_eq!(fading(0.0), 1.0);
        assert_eq!(fading(0.4), 1.0);
        assert!(fading(0.8) < 1.0);
        assert_eq!(fading(1.0), 0.0);
    }

    #[test]
    fn fading_only_ever_goes_one_way() {
        let mut last = f32::MAX;
        for step in 0..=20 {
            let now = fading(step as f32 / 20.0);
            assert!(now <= last, "it brightened at {step}");
            last = now;
        }
    }

    #[test]
    fn what_the_player_loses_looks_different_from_what_they_deal() {
        assert_ne!(TAKEN, DEALT);
        assert_ne!(EARNED, DEALT);
        assert_ne!(EARNED, TAKEN);
    }

    #[test]
    fn work_that_paid_floats_its_experience_by_the_professions_name() {
        let mut app = App::new();
        app.insert_resource(crate::i18n::english())
            .init_resource::<Time>()
            .init_resource::<Experience>()
            .add_message::<Paid>()
            .add_systems(Update, earn);
        app.world_mut().write_message(Paid {
            skill: "mining".into(),
            xp: 8,
            items: Vec::new(),
            at: Vec2::ZERO,
            total: None,
        });
        app.update();
        let said: Vec<String> = app
            .world_mut()
            .query::<&Text2d>()
            .iter(app.world())
            .map(|text| text.0.clone())
            .collect();
        assert_eq!(said, ["+8 Mining"]);
    }

    /// The pay that crosses into a level says so, once, and the next pay
    /// within it does not.
    #[test]
    fn work_that_crosses_a_level_says_the_level_it_reached() {
        let mut app = App::new();
        app.insert_resource(crate::i18n::english())
            .init_resource::<Time>()
            .init_resource::<Experience>()
            .add_message::<Paid>()
            .add_systems(Update, earn);
        let first = (0..u64::from(u32::MAX))
            .find(|&total| bevy_skills::level_in(professions(), "mining", total) >= 1)
            .expect("mining has a first level");
        let pay = |xp: u32, total: u64| Paid {
            skill: "mining".into(),
            xp,
            items: Vec::new(),
            at: Vec2::ZERO,
            total: Some(total),
        };
        let said = |app: &mut App| -> Vec<String> {
            let mut said: Vec<String> = app
                .world_mut()
                .query::<&Text2d>()
                .iter(app.world())
                .map(|text| text.0.clone())
                .collect();
            said.sort();
            said
        };

        let xp = u32::try_from(first).expect("a first level within a pay");
        app.world_mut()
            .resource_mut::<Experience>()
            .0
            .insert("mining".into(), first);
        app.world_mut().write_message(pay(xp, first));
        app.update();
        assert_eq!(
            said(&mut app),
            [format!("+{xp} Mining"), "Mining level 1".into()]
        );

        app.world_mut()
            .resource_mut::<Experience>()
            .0
            .insert("mining".into(), first + 1);
        app.world_mut().write_message(pay(1, first + 1));
        app.update();
        assert_eq!(said(&mut app).len(), 3, "a pay inside a level said one");
    }

    fn arena() -> (App, Entity, Entity) {
        let mut app = App::new();
        app.init_resource::<Time>();
        app.add_message::<Struck>()
            .add_systems(Update, (raise, drift).chain());
        let player = app
            .world_mut()
            .spawn((
                Player,
                Transform::from_xyz(10.0, 20.0, 0.0),
                GlobalTransform::from_xyz(10.0, 20.0, 0.0),
            ))
            .id();
        let worm = app
            .world_mut()
            .spawn((
                Transform::from_xyz(-40.0, 5.0, 0.0),
                GlobalTransform::from_xyz(-40.0, 5.0, 0.0),
            ))
            .id();
        (app, player, worm)
    }

    fn strike(app: &mut App, who: Entity, amount: u32) {
        app.world_mut().write_message(Struck {
            who,
            from: None,
            amount,
        });
        app.update();
    }

    fn numbers(app: &mut App) -> Vec<(String, Color, Vec3)> {
        app.world_mut()
            .query::<(&Text2d, &TextColor, &Transform)>()
            .iter(app.world())
            .map(|(text, colour, at)| (text.0.clone(), colour.0, at.translation))
            .collect()
    }

    #[test]
    fn a_blow_that_landed_floats_a_number_over_the_body() {
        let (mut app, player, _) = arena();
        strike(&mut app, player, 30);

        let shown = numbers(&mut app);
        assert_eq!(shown.len(), 1, "{} numbers for one blow", shown.len());
        assert_eq!(shown[0].0, "-3");
        assert_eq!(shown[0].1, TAKEN, "the player's own damage is not red");
        assert!(
            shown[0].2.y > 20.0,
            "the number started at the player's feet"
        );
    }

    #[test]
    fn damage_dealt_reads_differently_from_damage_taken() {
        let (mut app, _, worm) = arena();
        strike(&mut app, worm, 20);
        let shown = numbers(&mut app);
        assert_eq!(shown[0].0, "-2");
        assert_eq!(shown[0].1, DEALT);
    }

    /// Health counts tenths and a number reads points, rounded up: half a
    /// point taken still reads as one.
    #[test]
    fn a_number_reads_points_not_tenths() {
        let (mut app, _, worm) = arena();
        strike(&mut app, worm, 5);
        assert_eq!(numbers(&mut app)[0].0, "-1");
    }

    #[test]
    fn numbers_rise_and_then_clear_themselves_away() {
        let (mut app, player, _) = arena();
        strike(&mut app, player, 1);
        let started = numbers(&mut app)[0].2.y;

        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(0.2));
        app.update();
        assert!(numbers(&mut app)[0].2.y > started, "it did not rise");

        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(LIFE));
        app.update();
        assert!(
            numbers(&mut app).is_empty(),
            "the number is still on screen"
        );
    }

    #[test]
    fn a_body_that_is_gone_floats_nothing() {
        let (mut app, _, worm) = arena();
        app.world_mut().entity_mut(worm).despawn();
        strike(&mut app, worm, 4);
        assert!(numbers(&mut app).is_empty());
    }

    #[test]
    fn a_number_leaves_to_one_side_rather_than_through_the_motes() {
        let (mut app, player, _) = arena();
        strike(&mut app, player, 2);
        let started = numbers(&mut app)[0].2;

        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(0.3));
        app.update();
        let now = numbers(&mut app)[0].2;

        assert!(now.y > started.y, "it did not rise");
        assert!(
            (now.x - 10.0).abs() > (started.x - 10.0).abs(),
            "it went straight up through the burst"
        );
    }

    #[test]
    fn two_blows_at_once_do_not_draw_one_number_on_top_of_another() {
        let (mut app, player, worm) = arena();
        app.world_mut().write_message(Struck {
            who: player,
            from: None,
            amount: 1,
        });
        app.world_mut().write_message(Struck {
            who: worm,
            from: None,
            amount: 1,
        });
        app.update();

        let shown = numbers(&mut app);
        assert_eq!(shown.len(), 2);
        assert_ne!(shown[0].2, shown[1].2, "both numbers are in one place");
    }
}
