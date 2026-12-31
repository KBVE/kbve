//! A plate over each mouth of the lift the player is near: which car boards
//! there, and when, read off the timetable both ends walk by. In a car, one
//! over the player instead: which way it goes, and the way off it.

use bevy::prelude::*;
use kbve_i18n::I18n;
use rareicon_world::structures::{self, CARS, Mouth, Side, Storey};
use rareicon_world::{TILE_SIZE, WorldTime};

use super::{theme, widget};
use crate::GameSet;
use crate::actor::player::Player;
use crate::i18n::keys;
use crate::scenery::lift::{MOUTH_NEAR, nearest_mouth, spot};

pub struct LiftPlatePlugin;

impl Plugin for LiftPlatePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, raise)
            .add_systems(Update, show.in_set(GameSet::Present));
    }
}

/// Art pixels over the floor the plate's point stands at.
const OVER: f32 = 46.0;

/// The pointer under a plate, a square on its corner.
const POINT: f32 = 7.0;

#[derive(Component)]
enum Plate {
    /// Over the nearest tower's mouth of this car.
    Mouth(usize),
    /// Over the player, in a car.
    Rider,
}

#[derive(Component)]
struct Named;

#[derive(Component)]
struct Said;

/// What a plate shows, kept so its words are written only when they change.
#[derive(Component, Default, PartialEq)]
struct Showing(Option<Line>);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Line {
    Mouth { which: usize, top: bool, word: Word },
    Ride(Ride),
}

/// Which way a car goes next, or is going, and the side it is left by when it
/// next opens.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Ride {
    up: bool,
    off: Side,
    word: Word,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Word {
    Boarding,
    LastCall(u32),
    In(u32),
}

fn raise(mut commands: Commands) {
    for plate in (0..CARS).map(Plate::Mouth).chain([Plate::Rider]) {
        commands.spawn((
            plate,
            Showing::default(),
            Node {
                position_type: PositionType::Absolute,
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            },
            Visibility::Hidden,
            children![
                (
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        padding: UiRect::axes(Val::Px(4.0), Val::Px(2.0)),
                        border_radius: BorderRadius::all(Val::Px(theme::RADIUS / 2.0)),
                        ..default()
                    },
                    BackgroundColor(theme::PLATE),
                    children![
                        (Named, widget::shadowed("", theme::SMALL_TEXT, theme::FAINT)),
                        (Said, widget::shadowed("", theme::TEXT, theme::INK)),
                    ],
                ),
                (
                    Node {
                        width: Val::Px(POINT),
                        height: Val::Px(POINT),
                        margin: UiRect::top(Val::Px(-POINT / 2.0)),
                        ..default()
                    },
                    UiTransform::from_rotation(Rot2::degrees(45.0)),
                    BackgroundColor(theme::PLATE),
                ),
            ],
        ));
    }
}

fn word(mouth: Mouth) -> Word {
    match mouth {
        Mouth::Open { .. } => Word::Boarding,
        Mouth::LastCall { shuts_in } => Word::LastCall(shuts_in.ceil() as u32),
        Mouth::Shut { opens_in } => Word::In(opens_in.ceil() as u32),
    }
}

fn said(i18n: &I18n, top: bool, word: Word) -> String {
    match (word, top) {
        (Word::Boarding, false) => i18n.get(keys::lift::BOARDING_UP).to_string(),
        (Word::Boarding, true) => i18n.get(keys::lift::BOARDING_DOWN).to_string(),
        (Word::LastCall(s), _) => i18n.fmt(keys::lift::LAST_CALL, &[("s", &s)]),
        (Word::In(s), false) => i18n.fmt(keys::lift::UP_IN, &[("s", &s)]),
        (Word::In(s), true) => i18n.fmt(keys::lift::DOWN_IN, &[("s", &s)]),
    }
}

/// Car `which` at `now`, to a body in it.
fn ride(now: WorldTime, which: usize) -> Ride {
    let next = |top| structures::next(now, which, top);
    let top = next(true) < next(false);
    let mouth = structures::mouth(now, which, top);
    let sides = structures::sides(which);
    Ride {
        up: top != mouth.open(),
        off: if top { sides.top } else { sides.mouth },
        word: word(mouth),
    }
}

impl Line {
    fn heading(self, i18n: &I18n) -> &str {
        i18n.get(match self {
            Line::Mouth { which: 0, .. } => keys::lift::SOUTH_CAR,
            Line::Mouth { .. } => keys::lift::NORTH_CAR,
            Line::Ride(Ride { up: true, .. }) => keys::lift::RIDING_UP,
            Line::Ride(Ride { up: false, .. }) => keys::lift::RIDING_DOWN,
        })
    }

    fn body(self, i18n: &I18n) -> String {
        match self {
            Line::Mouth { top, word, .. } => said(i18n, top, word),
            Line::Ride(ride) => i18n
                .get(match ride.off {
                    Side::South => keys::lift::STEP_SOUTH,
                    Side::North => keys::lift::STEP_NORTH,
                    // No car opens east.
                    Side::West | Side::East => keys::lift::STEP_WEST,
                })
                .to_string(),
        }
    }

    fn word(self) -> Word {
        match self {
            Line::Mouth { word, .. } | Line::Ride(Ride { word, .. }) => word,
        }
    }
}

#[allow(clippy::type_complexity)]
fn show(
    i18n: Res<I18n>,
    scale: Res<UiScale>,
    clock: Res<crate::world::clock::Clock>,
    player: Query<(&Transform, Option<&Storey>), With<Player>>,
    mut plates: Query<(&Plate, &mut Showing, &mut Node, &mut Visibility, &Children)>,
    bodies: Query<&Children, Without<Plate>>,
    mut named: Query<&mut Text, (With<Named>, Without<Said>)>,
    mut words: Query<(&mut Text, &mut TextColor), (With<Said>, Without<Named>)>,
    sizes: Query<&ComputedNode>,
) {
    let Ok((at, storey)) = player.single() else {
        return;
    };
    let me = at.translation.truncate();
    let storey = storey.copied().unwrap_or_else(|| structures::storey_at(me));
    let top = storey == Storey::DECK;
    let car = structures::shaft_car(me);
    let near = match car {
        Some(_) => None,
        None => nearest_mouth(me, top).map(|(tower, _)| tower),
    };
    for (plate, mut showing, mut node, mut shown, children) in &mut plates {
        let up = match *plate {
            Plate::Mouth(which) => near.and_then(|tower| {
                let spot = spot(&tower, which, top);
                let word = word(structures::mouth(clock.0, which, top));
                (spot.distance(me) <= MOUTH_NEAR * TILE_SIZE as f32)
                    .then_some((spot, Line::Mouth { which, top, word }))
            }),
            Plate::Rider => car.map(|which| (me, Line::Ride(ride(clock.0, which)))),
        };
        let Some((on_screen, line)) =
            up.and_then(|(over, line)| Some((crate::iso::to_window_on_grid(over, OVER)?, line)))
        else {
            shown.set_if_neq(Visibility::Hidden);
            continue;
        };
        shown.set_if_neq(Visibility::Inherited);
        let now = Showing(Some(line));
        if *showing != now {
            for child in children
                .iter()
                .flat_map(|plate| bodies.get(plate).ok())
                .flatten()
            {
                if let Ok(mut text) = named.get_mut(*child) {
                    text.0 = line.heading(&i18n).to_string();
                }
                if let Ok((mut text, mut colour)) = words.get_mut(*child) {
                    text.0 = line.body(&i18n);
                    colour.0 = match line.word() {
                        Word::Boarding => theme::INK,
                        Word::LastCall(_) => theme::BRASS,
                        Word::In(_) => theme::FAINT,
                    };
                }
            }
            *showing = now;
        }
        // Stood on its point: the plate above, its pointer on what it is over.
        let size = children
            .first()
            .and_then(|plate| sizes.get(*plate).ok())
            .map_or(Vec2::ZERO, |computed| {
                computed.size() * computed.inverse_scale_factor()
            });
        let placed = on_screen / scale.0 - Vec2::new(size.x / 2.0, size.y + POINT / 2.0);
        let (left, top_at) = (Val::Px(placed.x.round()), Val::Px(placed.y.round()));
        if node.left != left || node.top != top_at {
            node.left = left;
            node.top = top_at;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rareicon_world::structures::{CAR_RIDES, CAR_WAITS, GATE_SWINGS};

    /// Every word a plate can say is in the catalog, with its count filled.
    #[test]
    fn a_plate_says_each_state_in_words() {
        let i18n = crate::i18n::english();
        for top in [false, true] {
            for word in [Word::Boarding, Word::LastCall(2), Word::In(14)] {
                let line = said(&i18n, top, word);
                assert!(!line.is_empty() && !line.contains("{{"), "{line}");
            }
        }
        assert!(said(&i18n, false, Word::In(14)).contains("14"));
        assert!(said(&i18n, true, Word::LastCall(2)).contains('2'));
        let deck = "Step west to the deck";
        let leg = CAR_WAITS + CAR_RIDES;
        for (which, ground) in ["Step south to the ground", "Step north to the ground"]
            .into_iter()
            .enumerate()
        {
            for (into, heading, body, open) in [
                (1.0, "Going up", ground, true),
                (CAR_WAITS - GATE_SWINGS / 2.0, "Going up", deck, false),
                (CAR_WAITS + 1.0, "Going up", deck, false),
                (leg + 1.0, "Going down", deck, true),
                (leg + CAR_WAITS + 1.0, "Going down", ground, false),
            ] {
                let elapsed = into + which as f64 * leg;
                let line = Line::Ride(ride(WorldTime { elapsed }, which));
                assert_eq!(line.heading(&i18n), heading, "car {which}, {into}s in");
                assert_eq!(line.body(&i18n), body, "car {which}, {into}s in");
                let shut = matches!(line.word(), Word::In(_));
                assert_eq!(shut, !open, "car {which}, {into}s in");
            }
        }
    }

    /// The word changes with the shown second and not between.
    #[test]
    fn a_plate_word_moves_a_second_at_a_time() {
        let a = word(Mouth::Shut { opens_in: 4.2 });
        let b = word(Mouth::Shut { opens_in: 4.05 });
        let c = word(Mouth::Shut { opens_in: 3.9 });
        assert!(a == b && b != c);
    }
}
