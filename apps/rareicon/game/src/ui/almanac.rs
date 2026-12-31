//! The corner chip: time, day and season. On a phone it leaves the corner.

use bevy::prelude::*;
use kbve_i18n::I18n;

use crate::GameSet;
use crate::i18n::keys::almanac;
use crate::input::Touched;
use crate::ui::theme;
use crate::ui::widget::plated;
use crate::world::calendar::{Calendar, SEASONS};
use crate::world::daylight::TimeOfDay;
use rareicon_world::clock::Quarter;
use rareicon_world::weather::{Strength, Weather};

const TOGGLE: KeyCode = KeyCode::F4;

const MARGIN: f32 = 10.0;
/// Under the row of window buttons a phone draws along the top, which reach
/// 56 down. The corner is Slash's.
const UNDER_THE_PADS: f32 = 64.0;

const BAR_WIDTH: f32 = 88.0;
const BAR_HEIGHT: f32 = 3.0;

const FILL: Color = theme::ACCENT;
const GROOVE: Color = Color::srgba(0.0, 0.0, 0.0, 0.55);

#[derive(Component)]
struct Almanac;

#[derive(Component)]
struct Hour;

#[derive(Component)]
struct Date;

#[derive(Component)]
struct Through;

/// The weather now, under the date.
#[derive(Component)]
struct Sky;

pub struct AlmanacPlugin;

impl Plugin for AlmanacPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, raise).add_systems(
            Update,
            (tick, told, toggle, settle, make_way_for_war).in_set(GameSet::Present),
        );
    }
}

/// Where the almanac stood before a war moved it.
type Stood = (Val, Val, Val, Val, AlignItems);

/// In War Sim the bottom is the commander's panel and the top right the
/// minimap: the almanac goes to the top left, where the body's bars were, and
/// back to where it stood after.
fn make_way_for_war(
    war: Option<Res<crate::front::WarSim>>,
    mut stood: Local<Option<Stood>>,
    mut almanacs: Query<&mut Node, With<Almanac>>,
) {
    if war.is_some() == stood.is_some() {
        return;
    }
    for mut node in &mut almanacs {
        match stood.take() {
            None => {
                *stood = Some((
                    node.top,
                    node.bottom,
                    node.left,
                    node.right,
                    node.align_items,
                ));
                node.top = Val::Px(MARGIN);
                node.bottom = Val::Auto;
                node.left = Val::Px(MARGIN);
                node.right = Val::Auto;
                node.align_items = AlignItems::Start;
            }
            Some((top, bottom, left, right, align)) => {
                node.top = top;
                node.bottom = bottom;
                node.left = left;
                node.right = right;
                node.align_items = align;
            }
        }
    }
}

fn raise(mut commands: Commands) {
    commands.spawn((
        Almanac,
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(MARGIN),
            bottom: Val::Px(MARGIN),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::End,
            row_gap: Val::Px(2.0),
            ..default()
        },
        children![
            (Hour, plated("--:--", theme::TITLE_TEXT, theme::INK)),
            // Plated like the hour: on a phone it sits over the world.
            (Date, plated("", theme::SMALL_TEXT, theme::FAINT)),
            (Sky, plated("", theme::SMALL_TEXT, theme::FAINT)),
            (
                Node {
                    width: Val::Px(BAR_WIDTH),
                    height: Val::Px(BAR_HEIGHT),
                    border_radius: BorderRadius::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(GROOVE),
                children![(
                    Through,
                    Node {
                        width: Val::Percent(0.0),
                        height: Val::Percent(100.0),
                        border_radius: BorderRadius::all(Val::Px(1.0)),
                        ..default()
                    },
                    BackgroundColor(FILL),
                )],
            ),
        ],
    ));
}

fn tick(
    clock: Res<TimeOfDay>,
    calendar: Res<Calendar>,
    mut hour: Query<&mut Text, (With<Hour>, Without<Date>)>,
    mut date: Query<&mut Text, (With<Date>, Without<Hour>)>,
    mut bar: Query<&mut Node, With<Through>>,
    mut shown: Local<Option<((u32, u32), (u32, Quarter, u32))>>,
    i18n: Res<I18n>,
) {
    let through = calendar.through(clock.clock);
    let season = calendar.season(clock.clock);
    let hands = hands(clock.hour());
    let day = (calendar.day_of_year(), season, calendar.year());
    let was = shown.replace((hands, day));

    if was.map(|(hands, _)| hands) != Some(hands) {
        let face = clock_face(clock.hour());
        for mut text in &mut hour {
            if text.0 != face {
                text.0 = face.clone();
            }
        }
    }

    if was.map(|(_, day)| day) != Some(day) {
        // The default font subset has no middle dot; it drew as a box.
        let written = dated(&i18n, calendar.day_of_year(), season, calendar.year());
        for mut text in &mut date {
            if text.0 != written {
                text.0 = written.clone();
            }
        }
    }

    // Fraction of the current season, not of the year.
    let into = (through * SEASONS as f32).fract();
    // Whole pixels of the bar: the fill creeps a pixel every ~49s, and a
    // written `Node` relayouts the UI tree, so the frames between are free.
    let width = Val::Px((into * BAR_WIDTH).floor());
    for mut node in &mut bar {
        if node.width != width {
            node.width = width;
        }
    }
}

/// Names the weather the world clock is under, as it is drawn.
fn told(
    clock: Option<Res<crate::world::clock::Clock>>,
    under: Option<Res<crate::iso::weather::Under>>,
    held: Option<Res<crate::iso::weather::HeldStrength>>,
    mut sky: Query<&mut Text, With<Sky>>,
    mut shown: Local<Option<(Weather, Strength)>>,
    i18n: Res<I18n>,
) {
    let weather = crate::iso::weather::now(clock.as_deref(), under.as_deref());
    let strength = crate::iso::weather::strength_now(clock.as_deref(), held.as_deref());
    if shown.replace((weather, strength)) == Some((weather, strength)) {
        return;
    }
    let named = i18n.get(weather_key(weather, strength));
    for mut text in &mut sky {
        if text.0 != named {
            text.0 = named.to_string();
        }
    }
}

fn weather_key(weather: Weather, strength: Strength) -> &'static str {
    match (weather, strength) {
        (Weather::Clear, _) => almanac::weather::CLEAR,
        (Weather::Overcast, _) => almanac::weather::OVERCAST,
        (Weather::Rain, Strength::Light) => almanac::weather::DRIZZLE,
        (Weather::Rain, Strength::Steady) => almanac::weather::RAIN,
        (Weather::Rain, Strength::Heavy) => almanac::weather::STORM,
        (Weather::Fog, Strength::Light) => almanac::weather::HAZE,
        (Weather::Fog, Strength::Steady) => almanac::weather::FOG,
        (Weather::Fog, Strength::Heavy) => almanac::weather::THICK_FOG,
    }
}

/// `day_of_year` counts from nought; the chip counts from one.
fn dated(i18n: &I18n, day_of_year: u32, season: Quarter, year: u32) -> String {
    let season = match season {
        Quarter::Spring => almanac::season::SPRING,
        Quarter::Summer => almanac::season::SUMMER,
        Quarter::Autumn => almanac::season::AUTUMN,
        Quarter::Winter => almanac::season::WINTER,
    };
    i18n.fmt(
        almanac::DATE,
        &[
            ("day", &(day_of_year + 1)),
            ("season", &i18n.get(season)),
            ("year", &year),
        ],
    )
}

/// Twenty-four hour: nothing in this world cuts the day at noon.
fn clock_face(hour: f32) -> String {
    let (whole, minutes) = hands(hour);
    format!("{whole:02}:{minutes:02}")
}

fn hands(hour: f32) -> (u32, u32) {
    let whole = hour.floor().rem_euclid(24.0) as u32;
    let minutes = ((hour - hour.floor()) * 60.0).floor() as u32;
    (whole, minutes)
}

fn settle(touched: Option<Res<Touched>>, mut plates: Query<&mut Node, With<Almanac>>) {
    if !touched.is_some_and(|touched| touched.is_changed() && touched.0) {
        return;
    }
    for mut node in &mut plates {
        node.top = Val::Px(UNDER_THE_PADS);
        node.bottom = Val::Auto;
        node.left = Val::Px(0.0);
        node.right = Val::Px(0.0);
        node.align_items = AlignItems::Center;
    }
}

fn toggle(keys: Res<ButtonInput<KeyCode>>, mut plates: Query<&mut Visibility, With<Almanac>>) {
    if !keys.just_pressed(TOGGLE) {
        return;
    }
    for mut showing in &mut plates {
        *showing = match *showing {
            Visibility::Hidden => Visibility::Inherited,
            _ => Visibility::Hidden,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_moves_the_clock_out_from_under_slash() {
        let mut app = App::new();
        app.init_resource::<Touched>().add_systems(Update, settle);
        let plate = app.world_mut().spawn((Almanac, Node::default())).id();
        let node = |app: &App| app.world().get::<Node>(plate).unwrap().clone();

        app.update();
        assert_eq!(node(&app).top, Val::Auto);

        app.world_mut().resource_mut::<Touched>().0 = true;
        app.update();
        assert_eq!(node(&app).top, Val::Px(UNDER_THE_PADS));
        assert_eq!(node(&app).bottom, Val::Auto);
        assert_eq!(node(&app).align_items, AlignItems::Center);
    }

    #[test]
    fn the_date_reads_day_season_and_year() {
        let i18n = crate::i18n::english();
        for season in [
            Quarter::Spring,
            Quarter::Summer,
            Quarter::Autumn,
            Quarter::Winter,
        ] {
            assert_eq!(
                dated(&i18n, 4, season, 2),
                format!("Day 5 · {} · Year 2", season.name())
            );
        }
    }

    #[test]
    fn the_clock_reads_like_a_clock() {
        assert_eq!(clock_face(0.0), "00:00");
        assert_eq!(clock_face(12.0), "12:00");
        assert_eq!(clock_face(23.999), "23:59");
        assert_eq!(clock_face(24.0), "00:00");
    }

    #[test]
    fn no_hour_comes_out_ragged() {
        for step in 0..2000 {
            let face = clock_face(step as f32 * 24.0 / 2000.0);
            assert_eq!(face.len(), 5, "the clock read {face}");
            assert_eq!(&face[2..3], ":", "the clock read {face}");
        }
    }
}
