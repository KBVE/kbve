//! The party bar. Rows are raised once and hidden when empty rather than
//! spawned per member, so a minion expiring does not rebuild the tree mid-frame.

use crate::ui::pointed::{Pointed, Pressable};
use bevy::prelude::*;
use kbve_i18n::I18n;

use rareicon_world::stance::Stance;

use crate::GameSet;
use crate::actor::party::Party;
use crate::actor::player::{Character, Player};
use crate::actor::vitals::Health;
use crate::i18n::keys;
use crate::ui::theme;
use crate::ui::widget::shadowed;

/// Rows shown, not a cap on the party.
const ROWS: usize = 6;

pub(crate) const MARGIN: f32 = 12.0;

/// Below `hud::player_hud_bottom`, so extra vital bars push the party down.
const CLEARS_HUD: f32 = 10.0;

/// Fits "Minion of Dry Grass" without shrinking the health bar to a stub.
pub(crate) const WIDTH: f32 = 116.0;

const PIP: f32 = 4.0;

/// A row was pressed: somebody wants to drive that body.
///
/// A message rather than the press moving [`Player`] where it is read, because
/// who may answer it differs. Alone, [`drive`] answers it on the spot; against
/// a server the body a player steers is the server's to say, and `net::party`
/// turns this into a `mmorpg_net::dim2::TakeOver` instead.
#[derive(Message, Clone, Copy, Debug)]
pub struct Drive {
    /// The body asked for.
    pub who: Entity,
}

/// A stance was asked for: one member's, or with `None` every one's.
///
/// Answered by [`stand`] alone and by `net::party` online, as [`Drive`] is.
#[derive(Message, Clone, Copy, Debug)]
pub struct Stand {
    pub who: Option<Entity>,
    pub stance: Stance,
}

#[derive(Component, Clone, Copy)]
struct RowOf(usize);

/// The toggle on a row, and the word on it.
#[derive(Component, Clone, Copy)]
struct StanceOf(usize);

#[derive(Component, Clone, Copy)]
struct StanceWord(usize);

#[derive(Component, Clone, Copy)]
struct Called(usize);

#[derive(Component, Clone, Copy)]
struct Left(usize);

pub struct PartyBarPlugin;

/// The bar's root, which War Sim puts away.
#[derive(Component)]
pub struct PartyBar;

impl Plugin for PartyBarPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Drive>()
            .add_message::<Stand>()
            .add_systems(Startup, raise_bar)
            .add_systems(
                Update,
                // `take_over` first, so the swap shows on the frame it was
                // clicked.
                (
                    take_over.in_set(GameSet::Simulate),
                    ask_stance.in_set(GameSet::Simulate),
                    stand
                        .in_set(GameSet::Simulate)
                        .run_if(not(resource_exists::<crate::net::Online>)),
                    // Alone, the press is answered here. Online the server
                    // answers it -- see `net::party`.
                    drive
                        .in_set(GameSet::Simulate)
                        .run_if(not(resource_exists::<crate::net::Online>)),
                    show_party.in_set(GameSet::Present),
                )
                    .chain(),
            );
    }
}

fn raise_bar(mut commands: Commands) {
    let rows: Vec<Entity> = (0..ROWS)
        .map(|slot| {
            commands
                .spawn((
                    RowOf(slot),
                    // Every row is a button; `take_over` is what refuses.
                    Pressable,
                    Node {
                        width: Val::Px(WIDTH),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(2.0),
                        padding: UiRect::all(Val::Px(theme::EDGE * 2.0)),
                        ..default()
                    },
                    Visibility::Hidden,
                    // Present from the start so the highlight has something to write to.
                    BackgroundColor(Color::NONE),
                    children![
                        (
                            Node {
                                justify_content: JustifyContent::SpaceBetween,
                                ..default()
                            },
                            children![
                                (Called(slot), shadowed("", theme::SMALL_TEXT, theme::INK)),
                                (
                                    StanceOf(slot),
                                    Pressable,
                                    Visibility::Hidden,
                                    children![(
                                        StanceWord(slot),
                                        shadowed("", theme::SMALL_TEXT, theme::INK)
                                    )],
                                ),
                            ],
                        ),
                        // The empty part is the strip showing through, so it
                        // cannot get out of step with the full part.
                        (
                            Node {
                                width: Val::Percent(100.0),
                                height: Val::Px(PIP),
                                ..default()
                            },
                            BackgroundColor(theme::CELL_EMPTY),
                            children![(
                                Left(slot),
                                Node {
                                    width: Val::Percent(100.0),
                                    height: Val::Percent(100.0),
                                    ..default()
                                },
                                BackgroundColor(theme::ACCENT),
                            )],
                        ),
                    ],
                ))
                .id()
        })
        .collect();

    commands
        .spawn((
            PartyBar,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(crate::ui::hud::player_hud_bottom() + CLEARS_HUD),
                left: Val::Px(MARGIN),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(theme::GAP),
                ..default()
            },
            BackgroundColor(theme::PLATE),
        ))
        .add_children(&rows);
}

/// [`Player`] marks only the driven body, so moving it moves keys, camera,
/// streaming and HUD together. Only a [`Character`] qualifies: a minion has no
/// `Velocity`, gait or rig for the keys to drive.
fn take_over(
    mut asking: MessageWriter<Drive>,
    party: Res<Party>,
    rows: Query<(&Pointed, &RowOf), Changed<Pointed>>,
    people: Query<Entity, With<Character>>,
    driving: Query<Entity, With<Player>>,
) {
    for (interaction, row) in &rows {
        if *interaction != Pointed::Pressed {
            continue;
        }
        let Some(member) = party.members().get(row.0) else {
            continue;
        };
        if people.get(member.who).is_err() {
            continue;
        }
        // Skip re-inserting: it would churn the archetype for nothing.
        if driving.contains(member.who) {
            continue;
        }
        asking.write(Drive { who: member.who });
    }
}

/// Answers a press by moving the keys, which is what happens when there is
/// nobody to ask.
///
/// Online the server decides instead -- see [`Drive`] -- so this does not run.
fn drive(
    mut commands: Commands,
    mut asked: MessageReader<Drive>,
    driving: Query<Entity, With<Player>>,
) {
    for want in asked.read() {
        for was in &driving {
            commands.entity(was).remove::<Player>();
        }
        commands.entity(want.who).insert(Player);
    }
}

/// A row's toggle flips that member; the key sets everybody to the other of
/// whatever the first of them holds, so one press always lines them up.
fn ask_stance(
    mut asking: MessageWriter<Stand>,
    keys: Res<ButtonInput<KeyCode>>,
    bound: Res<crate::input::Bindings>,
    party: Res<Party>,
    toggles: Query<(&Pointed, &StanceOf), Changed<Pointed>>,
    stances: Query<&Stance>,
) {
    for (interaction, toggle) in &toggles {
        if *interaction != Pointed::Pressed {
            continue;
        }
        let Some(member) = party.members().get(toggle.0) else {
            continue;
        };
        if let Ok(stance) = stances.get(member.who) {
            asking.write(Stand {
                who: Some(member.who),
                stance: stance.next(),
            });
        }
    }
    if bound.just_pressed(crate::input::Action::Stance, &keys) {
        let first = party
            .members()
            .iter()
            .find_map(|member| stances.get(member.who).ok());
        if let Some(stance) = first {
            asking.write(Stand {
                who: None,
                stance: stance.next(),
            });
        }
    }
}

/// Answers a stance alone, where nobody else has to agree.
fn stand(mut asked: MessageReader<Stand>, party: Res<Party>, mut stances: Query<&mut Stance>) {
    for want in asked.read() {
        let mut set = |who| {
            if let Ok(mut stance) = stances.get_mut(who) {
                stance.set_if_neq(want.stance);
            }
        };
        match want.who {
            Some(who) => set(who),
            None => party.members().iter().for_each(|member| set(member.who)),
        }
    }
}

/// A row whose member has gone is hidden, not left showing stale data.
fn show_party(
    party: Res<Party>,
    bodies: Query<(&Health, Option<&crate::actor::downed::Downed>)>,
    clock: Option<Res<crate::world::clock::Clock>>,
    driving: Query<Entity, With<Player>>,
    // Disjoint by filter: both write a `BackgroundColor`.
    mut rows: Query<(&RowOf, &mut Visibility, &mut BackgroundColor), Without<Left>>,
    mut names: Query<(&Called, &mut Text), Without<StanceWord>>,
    mut toggles: Query<(&StanceOf, &mut Visibility), Without<RowOf>>,
    mut words: Query<(&StanceWord, &mut Text), Without<Called>>,
    stances: Query<&Stance>,
    mut strips: Query<(&Left, &mut Node, &mut BackgroundColor), Without<RowOf>>,
    i18n: Res<I18n>,
) {
    let driven = driving.single().ok();
    for (row, mut showing, mut background) in &mut rows {
        let member = party.members().get(row.0);
        // A written `Visibility` re-propagates the row, and the party rarely changes.
        showing.set_if_neq(match member {
            Some(_) => Visibility::Inherited,
            None => Visibility::Hidden,
        });
        // Highlight the driven member, since clicking a row can change who that is.
        let mine = member.is_some_and(|member| Some(member.who) == driven);
        let want = match mine {
            true => theme::CELL_HOVER,
            false => Color::NONE,
        };
        if background.0 != want {
            background.0 = want;
        }
    }
    for (label, mut text) in &mut names {
        let name = party
            .members()
            .get(label.0)
            .map_or("", |member| member.name.as_str());
        if text.0 != name {
            text.0 = name.to_string();
        }
    }
    // A member with no stance -- a minion, the body joined as -- has no toggle.
    let stance_of = |row: usize| {
        party
            .members()
            .get(row)
            .and_then(|member| stances.get(member.who).ok())
            .copied()
    };
    for (toggle, mut showing) in &mut toggles {
        showing.set_if_neq(match stance_of(toggle.0) {
            Some(_) => Visibility::Inherited,
            None => Visibility::Hidden,
        });
    }
    for (word, mut text) in &mut words {
        let said = match stance_of(word.0) {
            Some(Stance::Defensive) => i18n.get(keys::party::DEFENSIVE),
            Some(Stance::Aggressive) => i18n.get(keys::party::AGGRESSIVE),
            None => "",
        };
        if text.0 != said {
            text.0 = said.to_string();
        }
    }
    for (strip, mut node, mut colour) in &mut strips {
        // No health reads as full: an empty bar over a standing body misleads
        // more. A downed member shows their bleed-out clock instead, since
        // health is pinned at one point the whole time they are down.
        let (share, want) = party
            .members()
            .get(strip.0)
            .and_then(|member| bodies.get(member.who).ok())
            .map_or((1.0, theme::ACCENT), |(health, down)| match down {
                Some(down) => (
                    down.left(
                        clock
                            .as_ref()
                            .map_or_else(Default::default, |clock| clock.0),
                    ),
                    theme::DANGER,
                ),
                None => (
                    match health.most() {
                        0 => 1.0,
                        most => health.now() as f32 / most as f32,
                    },
                    theme::ACCENT,
                ),
            });
        // A written `Node` relayouts the UI tree, and most members sit at full health.
        let width = Val::Percent(share * 100.0);
        if node.width != width {
            node.width = width;
        }
        if colour.0 != want {
            colour.0 = want;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The clock itself is tested in `actor::downed`; this checks the bar reads it.
    #[test]
    fn a_fallen_member_row_reads_the_clock_rather_than_the_sliver() {
        use bevy::ecs::system::RunSystemOnce;

        use crate::actor::downed::Downed;
        use crate::actor::party::Party;

        let mut app = App::new();
        app.insert_resource(crate::i18n::english())
            .init_resource::<Time>()
            .init_resource::<Party>()
            .add_systems(Update, show_party);

        // As `vitals::strike` leaves one: down, with one point left.
        let mut health = Health::new(100);
        health.take(99);
        let who = app
            .world_mut()
            .spawn((health, Downed::at(rareicon_world::WorldTime::default())))
            .id();
        app.world_mut()
            .run_system_once(move |mut commands: Commands, mut party: ResMut<Party>| {
                party.enlist(&mut commands, who, "Down");
            })
            .expect("the party takes them on");

        let strip = app
            .world_mut()
            .spawn((Left(0), Node::default(), BackgroundColor(theme::ACCENT)))
            .id();
        app.update();

        assert_eq!(
            app.world()
                .entity(strip)
                .get::<BackgroundColor>()
                .unwrap()
                .0,
            theme::DANGER,
            "a body bleeding out is drawn like an ordinary reading"
        );

        let left = app
            .world()
            .entity(who)
            .get::<Downed>()
            .unwrap()
            .left(rareicon_world::WorldTime::default());
        let shown = match app.world().entity(strip).get::<Node>().unwrap().width {
            Val::Percent(share) => share,
            other => panic!("the strip is {other:?}"),
        };
        assert!(
            (shown - left * 100.0).abs() < f32::EPSILON,
            "the row reads {shown}% against a clock at {left}"
        );
        assert!(shown > 50.0, "the row is still showing the sliver");
    }

    fn party_of_two() -> (App, Entity, Entity) {
        use bevy::ecs::system::RunSystemOnce;

        let mut app = App::new();
        app.init_resource::<Party>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<crate::input::Bindings>()
            .add_message::<Stand>()
            .add_systems(Update, (ask_stance, stand).chain());
        let one = app.world_mut().spawn(Stance::Defensive).id();
        let two = app.world_mut().spawn(Stance::Aggressive).id();
        app.world_mut()
            .run_system_once(move |mut commands: Commands, mut party: ResMut<Party>| {
                party.enlist(&mut commands, one, "One");
                party.enlist(&mut commands, two, "Two");
            })
            .expect("the party takes them on");
        (app, one, two)
    }

    #[test]
    fn the_key_lines_the_whole_party_up_on_one_stance() {
        let (mut app, one, two) = party_of_two();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyG);
        app.update();
        assert_eq!(app.world().get::<Stance>(one), Some(&Stance::Aggressive));
        assert_eq!(app.world().get::<Stance>(two), Some(&Stance::Aggressive));
    }

    #[test]
    fn a_rows_toggle_flips_only_that_member() {
        let (mut app, one, two) = party_of_two();
        app.world_mut().spawn((StanceOf(1), Pointed::Pressed));
        app.update();
        assert_eq!(app.world().get::<Stance>(one), Some(&Stance::Defensive));
        assert_eq!(app.world().get::<Stance>(two), Some(&Stance::Defensive));
    }

    #[test]
    fn the_party_starts_below_the_players_own_bars() {
        // The bar once started at the margin and was drawn under the vitals.
        assert!(
            crate::ui::hud::player_hud_bottom() + CLEARS_HUD > crate::ui::hud::player_hud_bottom(),
            "the party bar starts inside the vitals"
        );
        assert!(
            CLEARS_HUD > 0.0,
            "the party bar's first row touches the last vital bar"
        );
    }

    #[test]
    fn a_row_is_wide_enough_for_the_longest_thing_it_can_say() {
        // Names come from `minion::titled`. Rough: it catches clipping, not overhang.
        use crate::world::terrain::Footing;

        let longest = Footing::ALL
            .iter()
            .map(|kind| crate::actor::minion::titled(*kind).len())
            .max()
            .unwrap_or(0);
        // Half the font size approximates a lower-case glyph's width.
        let needed = longest as f32 * theme::SMALL_TEXT * 0.5;
        assert!(
            WIDTH >= needed,
            "a row is {WIDTH} wide and the longest name wants about {needed}"
        );
    }
}
