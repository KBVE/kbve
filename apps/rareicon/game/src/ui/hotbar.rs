//! The spell bar. A slot holds a spell, not an item: the rune count is read from
//! the bag every frame, so running out greys the slot rather than emptying it.

use bevy::prelude::*;
use kbve_i18n::I18n;

use super::{theme, widget};
use crate::GameSet;
use crate::actor::player::Player;
use crate::actor::spell::{Cast, Cooling, Fizzled, Gathering, Interrupted, SPELLS, Spell};
use crate::actor::vitals::{Dead, Mana};
use crate::i18n::keys;
use crate::input::{Bindings, SLOT_ACTIONS};
use crate::ui::inventory::Carried;
use crate::ui::widget::{plated, shadowed};

/// One per spell, not per key: empty squares would promise spells that do not exist.
const SLOTS: usize = SPELLS.len();

const MARGIN: f32 = 12.0;

/// Seconds a fizzle's reason stays up.
const SAID_FOR: f32 = 1.4;

const SPENT: Color = Color::srgba(1.0, 1.0, 1.0, 0.35);
const COOLING: Color = Color::srgba(0.0, 0.0, 0.0, 0.55);

/// The bar's root, which War Sim puts away.
#[derive(Component)]
pub struct Hotbar;

/// A resource, not a constant, so the bar can be rearranged later.
#[derive(Resource, Debug)]
pub struct Bar(pub [Option<Spell>; SLOTS]);

impl Default for Bar {
    fn default() -> Self {
        let mut slots = [None; SLOTS];
        for (slot, spell) in SPELLS.into_iter().enumerate() {
            slots[slot] = Some(spell);
        }
        Self(slots)
    }
}

#[derive(Component, Debug, Clone, Copy)]
pub(crate) struct SlotOf(pub(crate) usize);

#[derive(Component)]
struct Tally(usize);

#[derive(Component)]
struct Sweep(usize);

#[derive(Component)]
struct Complaint(Timer);

/// Pixels. Matches the slot row's width.
const CAST_BAR_WIDE: f32 = theme::CELL_SIZE * 3.0;
const CAST_BAR_TALL: f32 = 6.0;

#[derive(Component)]
struct Casting;

#[derive(Component)]
struct CastFill;

#[derive(Component)]
struct CastName;

pub struct HotbarPlugin;

impl Plugin for HotbarPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Bar>()
            .add_systems(Startup, raise_bar)
            // Drawn after the cast resolves, so a count is never a frame behind.
            .add_systems(Update, press.in_set(GameSet::Input))
            .add_systems(
                Update,
                (show_slots, show_cast, complain).in_set(GameSet::Present),
            );
    }
}

fn raise_bar(mut commands: Commands, bar: Res<Bar>, bound: Res<Bindings>) {
    let slots: Vec<Entity> = (0..SLOTS)
        .map(|slot| {
            let key = bound.label(SLOT_ACTIONS[slot]);
            commands
                .spawn((
                    SlotOf(slot),
                    widget::cell(widget::Fill::Holding),
                    children![
                        (
                            Sweep(slot),
                            Node {
                                position_type: PositionType::Absolute,
                                width: Val::Percent(100.0),
                                height: Val::Percent(0.0),
                                bottom: Val::Px(0.0),
                                ..default()
                            },
                            BackgroundColor(COOLING),
                        ),
                        (
                            Node {
                                position_type: PositionType::Absolute,
                                top: Val::Px(1.0),
                                left: Val::Px(3.0),
                                ..default()
                            },
                            shadowed(key, theme::SMALL_TEXT, theme::FAINT),
                        ),
                        (
                            Tally(slot),
                            Node {
                                position_type: PositionType::Absolute,
                                bottom: Val::Px(1.0),
                                right: Val::Px(3.0),
                                ..default()
                            },
                            shadowed("", theme::SMALL_TEXT, theme::INK),
                        ),
                        // The spell's initial, as a placeholder until there is art.
                        shadowed(
                            bar.0[slot].map_or(String::new(), |spell| initial(spell).to_string()),
                            theme::TITLE_TEXT,
                            theme::ACCENT,
                        ),
                    ],
                ))
                .id()
        })
        .collect();

    commands
        .spawn((
            Hotbar,
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(MARGIN),
                // Full width and centred by layout, so adding a slot needs no arithmetic.
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(theme::ROW_GAP),
                ..default()
            },
            children![
                (
                    Complaint(Timer::from_seconds(SAID_FOR, TimerMode::Once)),
                    plated("", theme::TEXT, theme::ACCENT),
                    Visibility::Hidden,
                ),
                // Hidden rather than drawn empty when idle: an always-present
                // empty bar is one the eye learns to ignore.
                (
                    Casting,
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        row_gap: Val::Px(2.0),
                        ..default()
                    },
                    Visibility::Hidden,
                    children![
                        (CastName, shadowed("", theme::SMALL_TEXT, theme::INK)),
                        (
                            Node {
                                width: Val::Px(CAST_BAR_WIDE),
                                height: Val::Px(CAST_BAR_TALL),
                                border: UiRect::all(Val::Px(theme::EDGE)),
                                ..default()
                            },
                            BackgroundColor(theme::CELL_EMPTY),
                            BorderColor::all(theme::CELL_EDGE),
                            children![(
                                CastFill,
                                Node {
                                    width: Val::Percent(0.0),
                                    height: Val::Percent(100.0),
                                    ..default()
                                },
                                BackgroundColor(theme::ACCENT),
                            )],
                        ),
                    ],
                ),
            ],
        ))
        .with_children(|bar| {
            bar.spawn(widget::row(theme::GAP)).add_children(&slots);
        });
}

/// Read straight off [`Gathering`], so a cast broken off (`spell::break_off`)
/// takes its bar with it on the same frame.
fn show_cast(
    player: Query<Option<&Gathering>, With<Player>>,
    mut troughs: Query<&mut Visibility, With<Casting>>,
    mut fills: Query<&mut Node, With<CastFill>>,
    mut names: Query<&mut Text, With<CastName>>,
) {
    let Ok(gathering) = player.single() else {
        return;
    };
    let Ok(mut showing) = troughs.single_mut() else {
        return;
    };
    let Some(gathering) = gathering else {
        showing.set_if_neq(Visibility::Hidden);
        return;
    };
    showing.set_if_neq(Visibility::Inherited);
    if let Ok(mut fill) = fills.single_mut() {
        fill.width = Val::Percent(gathering.fraction() * 100.0);
    }
    if let Ok(mut name) = names.single_mut() {
        let said = gathering.spell.name();
        if name.0 != said {
            name.0 = said.to_string();
        }
    }
}

fn initial(spell: Spell) -> char {
    spell.name().chars().next().unwrap_or('?')
}

/// No aiming here: a thrown spell reads its line on release. An `ally` spell
/// does pick its body here, via [`picked`].
fn press(
    keys: Res<ButtonInput<KeyCode>>,
    bound: Res<Bindings>,
    bar: Res<Bar>,
    pointing: Res<crate::input::Pointing>,
    mut casts: MessageWriter<Cast>,
    player: Query<Entity, (With<Player>, Without<Dead>)>,
    friends: crate::actor::party::Standing,
    bench: Option<Res<crate::ui::craft::Bench>>,
) {
    let Ok(who) = player.single() else {
        return;
    };
    if bench.is_some_and(|bench| bench.is_open()) {
        return;
    }
    for (slot, spell) in bar.0.iter().enumerate() {
        let Some(spell) = spell else {
            continue;
        };
        if !bound.just_pressed(SLOT_ACTIONS[slot], &keys) {
            continue;
        }
        let at = match spell.lands_on_a_friend() {
            true => picked(pointing.0, who, &friends),
            false => None,
        };
        casts.write(Cast {
            who,
            spell: *spell,
            at,
        });
    }
}

/// World units; about a character wide.
const PICKS_WITHIN: f32 = 20.0;

/// `None` falls back to the caster, so a near miss never spends a rune on
/// nothing. Range is checked in `spell::cast`, not here.
fn picked(
    cursor: Option<Vec2>,
    caster: Entity,
    friends: &crate::actor::party::Standing,
) -> Option<Entity> {
    let cursor = cursor?;
    let (who, at) = crate::actor::party::nearest(cursor, friends)?;
    (who != caster && cursor.distance(at) <= PICKS_WITHIN).then_some(who)
}

/// Out of runes (faint slot) and cooling (sweep) are deliberately different signals.
fn show_slots(
    bar: Res<Bar>,
    carried: Carried,
    player: Query<(Option<&Cooling>, Option<&Mana>), With<Player>>,
    mut tallies: Query<(&Tally, &mut Text, &mut TextColor)>,
    mut sweeps: Query<(&Sweep, &mut Node)>,
    mut squares: Query<(&SlotOf, &mut BackgroundColor)>,
) {
    let Ok((cooling, mana)) = player.single() else {
        return;
    };
    // No bag reads as no runes, so the bar stays up between bodies.
    let runes_of = |spell| carried.get().map_or(0, |bag| bag.runes(spell));

    for (tally, mut text, mut colour) in &mut tallies {
        let Some(spell) = bar.0[tally.0] else {
            continue;
        };
        let held = runes_of(spell);
        let said = held.to_string();
        if text.0 != said {
            text.0 = said;
        }
        colour.set_if_neq(TextColor(match castable(spell, held, mana) {
            true => theme::INK,
            false => SPENT,
        }));
    }

    for (square, mut colour) in &mut squares {
        let Some(spell) = bar.0[square.0] else {
            continue;
        };
        colour.set_if_neq(BackgroundColor(
            match castable(spell, runes_of(spell), mana) {
                true => theme::CELL,
                false => theme::CELL_EMPTY,
            },
        ));
    }

    for (sweep, mut node) in &mut sweeps {
        let Some(spell) = bar.0[sweep.0] else {
            continue;
        };
        // Drains as the cooldown runs, so the square clears when ready.
        let share = cooling
            .and_then(|cooling| cooling.left(spell))
            .map_or(0.0, |(_, through)| 1.0 - through);
        // A written `Node` relayouts the UI tree, and most squares sit ready.
        let height = Val::Percent(share * 100.0);
        if node.height != height {
            node.height = height;
        }
    }
}

/// Cooldown aside. Which reason applies is said in words on key press ([`complain`]).
fn castable(spell: Spell, held: u16, mana: Option<&Mana>) -> bool {
    held > 0 && !mana.is_some_and(|mana| mana.now() < spell.draws())
}

fn complain(
    time: Res<Time>,
    mut broken: MessageReader<Interrupted>,
    mut fizzles: MessageReader<Fizzled>,
    player: Query<Entity, With<Player>>,
    mut said: Query<(&mut Complaint, &mut Text, &mut Visibility)>,
    i18n: Res<I18n>,
) {
    let Ok((mut complaint, mut text, mut showing)) = said.single_mut() else {
        return;
    };
    for cut in broken.read() {
        if player.single().is_ok_and(|who| who != cut.who) {
            continue;
        }
        text.0 = i18n.fmt(keys::hotbar::INTERRUPTED, &[("spell", &cut.spell.name())]);
        complaint.0.reset();
        *showing = Visibility::Inherited;
    }
    for fizzle in fizzles.read() {
        // Only the player's own failures belong on this bar.
        if player.single().is_ok_and(|who| who != fizzle.who) {
            continue;
        }
        text.0 = i18n.fmt(
            keys::hotbar::FIZZLED,
            &[
                ("spell", &fizzle.spell.name()),
                ("why", &i18n.get(fizzle.why.key())),
            ],
        );
        complaint.0.reset();
        *showing = Visibility::Inherited;
    }
    if complaint.0.tick(time.delta()).is_finished() {
        showing.set_if_neq(Visibility::Hidden);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_holds_every_spell_the_game_has() {
        let bar = Bar::default();
        for spell in SPELLS {
            assert!(
                bar.0.iter().flatten().any(|held| *held == spell),
                "{} is castable and not on the bar",
                spell.name()
            );
        }
    }

    /// Every `None` case must fall back to the caster rather than waste a rune.
    #[test]
    fn the_cursor_picks_a_friend_or_nobody() {
        use bevy::ecs::system::RunSystemOnce;

        let mut app = App::new();
        let me = app
            .world_mut()
            .spawn((crate::actor::party::Ours, Transform::default()))
            .id();
        let at = Vec2::new(64.0, 0.0);
        let ally = app
            .world_mut()
            .spawn((
                crate::actor::party::Ours,
                Transform::from_xyz(at.x, at.y, 0.0),
            ))
            .id();

        let ask = move |app: &mut App, cursor: Option<Vec2>| {
            app.world_mut()
                .run_system_once(move |friends: crate::actor::party::Standing| {
                    picked(cursor, me, &friends)
                })
                .expect("the picker runs")
        };

        assert_eq!(ask(&mut app, Some(at)), Some(ally), "the friend was missed");
        assert_eq!(
            ask(&mut app, Some(at + Vec2::splat(PICKS_WITHIN))),
            None,
            "a cursor well off a friend still picked them"
        );
        assert_eq!(
            ask(&mut app, Some(Vec2::ZERO)),
            None,
            "the caster picked themselves rather than falling back"
        );
        assert_eq!(
            ask(&mut app, None),
            None,
            "a cursor off the world picked somebody"
        );
    }

    #[test]
    fn every_slot_has_a_key() {
        assert!(
            SLOTS <= SLOT_ACTIONS.len(),
            "the bar has more slots than there are keys for them"
        );
    }

    #[test]
    fn each_slot_is_bound_to_its_own_key() {
        let bound = Bindings::default();
        let labels: Vec<&str> = (0..SLOTS).map(|at| bound.label(SLOT_ACTIONS[at])).collect();
        let mut seen = labels.clone();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(
            seen.len(),
            labels.len(),
            "two slots share a key: {labels:?}"
        );
    }
}
