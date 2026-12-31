//! The focused exhibit's panel: its name, and the controls that write its `Shown`.

use bevy::prelude::*;
use kbve_i18n::I18n;

use super::camera::{Gaze, Lens, switch};
use super::report::Asked;
use super::{Exhibit, Focus, Hall, Note, Notes, Shown, open};
use crate::actor::camera::PixelZoom;
use crate::i18n::keys::museum;
use crate::ui::pointed::{Pointed, Pressable};
use crate::ui::widget::{column, framed, label, row};
use crate::ui::{Solid, theme};

pub const SLOWEST: f32 = 0.25;
pub const FASTEST: f32 = 4.0;

/// One thing asked of the focused exhibit, by a key or a button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Turn(i32),
    Spin,
    Pause,
    Step,
    Clip(i32),
    Speed(i32),
    /// The next knob takes J and L.
    Knob,
    Set(i32),
    Lens,
    Report,
}

impl Ask {
    /// Shift sends these to the whole wing.
    fn spreads(self) -> bool {
        matches!(self, Ask::Turn(_) | Ask::Spin)
    }
}

/// The knob J and L turn, as an index into the focused exhibit's knobs.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Turning(pub usize);

#[derive(Component, Debug, Clone, Copy)]
struct Press(Ask);

#[derive(Component)]
struct Board;

/// Tables a `dev` build's last read of refused, by directory, with why: the
/// last good table stays in until the row is fixed.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct Refused(pub std::collections::BTreeMap<&'static str, String>);

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    Name,
    Slug,
    Sheet,
    Notes,
    Wing,
    Facing,
    Clip,
    Speed,
    Knobs,
    PlayWord,
    Camera,
    Keys,
    Refused,
}

pub struct PanelPlugin;

impl Plugin for PanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Turning>()
            .init_resource::<Refused>()
            .add_systems(OnEnter(crate::front::Way::Museum), raise)
            .add_systems(
                Update,
                (ask, hover, paint)
                    .chain()
                    .after(crate::GameSet::Camera)
                    .run_if(open),
            );
    }
}

/// Doubling or halving, so every pace a key reaches is one a frame count
/// divides evenly by.
pub fn faster(speed: f32, by: i32) -> f32 {
    (speed * 2f32.powi(by)).clamp(SLOWEST, FASTEST)
}

pub fn apply(shown: &mut Shown, ask: Ask, knob: usize) {
    match ask {
        Ask::Turn(by) => shown.turn(by),
        Ask::Spin => shown.spinning = !shown.spinning,
        Ask::Pause => shown.paused = !shown.paused,
        Ask::Step => {
            shown.paused = true;
            shown.step += 1;
        }
        Ask::Clip(by) if !shown.clips.is_empty() => {
            let of = shown.clips.len() as i32;
            shown.clip = (shown.clip as i32 + by).rem_euclid(of) as usize;
        }
        Ask::Speed(by) => shown.speed = faster(shown.speed, by),
        Ask::Set(by) => {
            if let Some(knob) = shown.knobs.get_mut(knob)
                && !knob.options.is_empty()
            {
                let of = knob.options.len() as i32;
                knob.at = (knob.at as i32 + by).rem_euclid(of) as usize;
            }
        }
        Ask::Clip(_) | Ask::Knob | Ask::Lens | Ask::Report => {}
    }
}

fn keyed(keys: &ButtonInput<KeyCode>) -> Vec<Ask> {
    [
        (KeyCode::KeyQ, Ask::Turn(-1)),
        (KeyCode::KeyE, Ask::Turn(1)),
        (KeyCode::KeyR, Ask::Spin),
        (KeyCode::Space, Ask::Pause),
        (KeyCode::Period, Ask::Step),
        (KeyCode::BracketLeft, Ask::Clip(-1)),
        (KeyCode::BracketRight, Ask::Clip(1)),
        (KeyCode::Minus, Ask::Speed(-1)),
        (KeyCode::Equal, Ask::Speed(1)),
        (KeyCode::NumpadSubtract, Ask::Speed(-1)),
        (KeyCode::NumpadAdd, Ask::Speed(1)),
        (KeyCode::KeyN, Ask::Knob),
        (KeyCode::KeyJ, Ask::Set(-1)),
        (KeyCode::KeyL, Ask::Set(1)),
    ]
    .into_iter()
    .filter(|(key, _)| keys.just_pressed(*key))
    .map(|(_, ask)| ask)
    .collect()
}

#[allow(clippy::too_many_arguments)]
fn ask(
    keys: Res<ButtonInput<KeyCode>>,
    pressed: Query<(&Pointed, &Press), Changed<Pointed>>,
    focus: Res<Focus>,
    exhibits: Query<(Entity, &Exhibit)>,
    mut shown: Query<&mut Shown>,
    mut turning: ResMut<Turning>,
    mut gaze: ResMut<Gaze>,
    mut zoom: ResMut<PixelZoom>,
    mut report: MessageWriter<Asked>,
) {
    let mut asks = keyed(&keys);
    asks.extend(
        pressed
            .iter()
            .filter(|(pointed, _)| **pointed == Pointed::Pressed)
            .map(|(_, press)| press.0),
    );
    if asks.is_empty() {
        return;
    }
    let whole = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    for ask in asks {
        if ask == Ask::Lens {
            switch(&mut gaze, &mut zoom);
            continue;
        }
        if ask == Ask::Report {
            report.write(Asked);
            continue;
        }
        let Some(focused) = focus.0 else {
            continue;
        };
        if ask == Ask::Knob {
            let of = shown.get(focused).map_or(0, |shown| shown.knobs.len());
            turning.0 = match of {
                0 => 0,
                of => (turning.0 + 1) % of,
            };
            continue;
        }
        if whole && ask.spreads() {
            let Ok((_, at)) = exhibits.get(focused) else {
                continue;
            };
            let wing = at.wing;
            // One answer for the wing, or a spin pressed over a mixed row
            // would set half of it turning and stop the rest.
            let spin = !shown.get(focused).is_ok_and(|shown| shown.spinning);
            for (entity, exhibit) in &exhibits {
                if exhibit.wing != wing {
                    continue;
                }
                if let Ok(mut shown) = shown.get_mut(entity) {
                    match ask {
                        Ask::Spin => shown.spinning = spin,
                        ask => apply(&mut shown, ask, turning.0),
                    }
                }
            }
        } else if let Ok(mut shown) = shown.get_mut(focused) {
            apply(&mut shown, ask, turning.0);
        }
    }
}

fn hover(mut buttons: Query<(&Pointed, &mut BackgroundColor), (With<Press>, Changed<Pointed>)>) {
    for (pointed, mut background) in &mut buttons {
        background.0 = match pointed {
            Pointed::Pressed => theme::PLATE_PRESSED,
            Pointed::Hovered => theme::CELL_HOVER,
            Pointed::None => theme::CELL,
        };
    }
}

fn button(parent: &mut ChildSpawnerCommands, ask: Ask, words: &str, line: Option<Line>) {
    let mut piece = parent.spawn((
        Press(ask),
        Pressable,
        Node {
            padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
            border: UiRect::all(Val::Px(theme::EDGE)),
            border_radius: BorderRadius::all(Val::Px(theme::RADIUS / 2.0)),
            ..default()
        },
        BackgroundColor(theme::CELL),
        BorderColor::all(theme::CELL_EDGE),
    ));
    piece.with_children(|piece| {
        let mut words = piece.spawn(label(words, theme::SMALL_TEXT, theme::INK));
        if let Some(line) = line {
            words.insert(line);
        }
    });
}

fn line(parent: &mut ChildSpawnerCommands, line: Line, size: f32, colour: Color) {
    parent.spawn((line, label("", size, colour)));
}

fn raise(i18n: Res<I18n>, mut turning: ResMut<Turning>, mut commands: Commands) {
    *turning = Turning::default();
    commands
        .spawn((
            Hall,
            Board,
            Solid,
            framed(Node {
                position_type: PositionType::Absolute,
                top: Val::Px(12.0),
                right: Val::Px(12.0),
                width: Val::Px(280.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(theme::ROW_GAP),
                padding: UiRect::all(Val::Px(theme::PAD)),
                display: Display::None,
                ..default()
            }),
            GlobalZIndex(theme::MENU_LAYER - 1),
        ))
        .with_children(|board| {
            line(board, Line::Name, theme::TITLE_TEXT, theme::INK);
            line(board, Line::Wing, theme::SMALL_TEXT, theme::ACCENT);
            line(board, Line::Slug, theme::SMALL_TEXT, theme::FAINT);
            line(board, Line::Sheet, theme::SMALL_TEXT, theme::FAINT);
            line(board, Line::Notes, theme::SMALL_TEXT, theme::INK);
            board.spawn(row(theme::GAP)).with_children(|row| {
                line(row, Line::Facing, theme::TEXT, theme::INK);
                button(row, Ask::Turn(-1), "<", None);
                button(row, Ask::Turn(1), ">", None);
                button(row, Ask::Spin, i18n.get(museum::SPIN), None);
            });
            board.spawn(row(theme::GAP)).with_children(|row| {
                line(row, Line::Clip, theme::TEXT, theme::INK);
                button(row, Ask::Clip(-1), "<", None);
                button(row, Ask::Clip(1), ">", None);
            });
            board.spawn(row(theme::GAP)).with_children(|row| {
                line(row, Line::Speed, theme::TEXT, theme::INK);
                button(row, Ask::Speed(-1), "-", None);
                button(row, Ask::Speed(1), "+", None);
                button(row, Ask::Pause, "", Some(Line::PlayWord));
                button(row, Ask::Step, i18n.get(museum::STEP), None);
            });
            board.spawn(row(theme::GAP)).with_children(|row| {
                line(row, Line::Knobs, theme::TEXT, theme::INK);
                button(row, Ask::Knob, i18n.get(museum::NEXT), None);
                button(row, Ask::Set(-1), "<", None);
                button(row, Ask::Set(1), ">", None);
            });
            board.spawn(row(theme::GAP)).with_children(|row| {
                button(row, Ask::Report, i18n.get(museum::REPORT), None);
            });
        });
    commands
        .spawn((
            Hall,
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(76.0),
                width: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
            GlobalZIndex(theme::MENU_LAYER - 1),
        ))
        .with_children(|bar| {
            bar.spawn((Solid, column(2.0))).with_children(|column| {
                column.spawn(row(theme::GAP)).with_children(|row| {
                    line(row, Line::Camera, theme::TEXT, theme::INK);
                    button(row, Ask::Lens, i18n.get(museum::CAMERA), None);
                });
                line(column, Line::Keys, theme::SMALL_TEXT, theme::FAINT);
                line(column, Line::Refused, theme::SMALL_TEXT, theme::DANGER);
            });
        });
}

fn told(
    i18n: &I18n,
    what: Line,
    gaze: &Gaze,
    zoom: f32,
    shown: Option<(&Exhibit, &Shown)>,
    notes: Option<&Notes>,
    knob: usize,
) -> String {
    let said = |key, args: &[(&str, &dyn std::fmt::Display)]| i18n.fmt(key, args);
    if let Some(words) = match what {
        Line::Camera => Some(format!(
            "{}, {}",
            i18n.get(match gaze.lens {
                Lens::Fixed => museum::FIXED,
                Lens::Free => museum::FREE,
            }),
            said(museum::ZOOM, &[("zoom", &zoom)])
        )),
        Line::Keys => Some(match (gaze.lens, shown.is_some()) {
            (Lens::Fixed, false) => format!(
                "{} / {}",
                i18n.get(museum::NOTHING_HERE),
                i18n.get(museum::KEYS_FIXED)
            ),
            (Lens::Fixed, true) => format!(
                "{} / {}",
                i18n.get(museum::KEYS_FIXED),
                i18n.get(museum::KEYS_SHOWN)
            ),
            (Lens::Free, _) => format!(
                "{} / {}",
                i18n.get(museum::KEYS_FREE),
                i18n.get(museum::KEYS_SHOWN)
            ),
        }),
        _ => None,
    } {
        return words;
    }
    let Some((exhibit, shown)) = shown else {
        return String::new();
    };
    if what == Line::Notes {
        return notes.map_or_else(String::new, |notes| noted(i18n, notes));
    }
    match what {
        Line::Name => exhibit.name.clone(),
        Line::Wing => i18n.get(exhibit.wing.name()).to_owned(),
        Line::Slug => exhibit.slug.clone(),
        Line::Sheet => match exhibit.sheet.is_empty() {
            true => i18n.get(museum::PAINTED).to_owned(),
            false => exhibit.sheet.clone(),
        },
        Line::Facing => {
            let facing = said(
                museum::FACING,
                &[("at", &(shown.facing + 1)), ("of", &shown.facings)],
            );
            match shown.spinning {
                true => format!("{facing}, {}", i18n.get(museum::SPINNING)),
                false => facing,
            }
        }
        Line::Clip => {
            let clip = shown.clip_name().unwrap_or_else(|| i18n.get(museum::STILL));
            said(museum::CLIP, &[("clip", &clip)])
        }
        Line::Speed => format!(
            "{}, {}",
            said(museum::SPEED, &[("speed", &shown.speed)]),
            i18n.get(match shown.paused {
                true => museum::PAUSED,
                false => museum::PLAYING,
            })
        ),
        Line::PlayWord => i18n
            .get(match shown.paused {
                true => museum::PLAY,
                false => museum::PAUSE,
            })
            .to_owned(),
        Line::Knobs => shown
            .knobs
            .iter()
            .enumerate()
            .map(|(n, at)| {
                let option = at.options.get(at.at).map_or("", String::as_str);
                let mark = if n == knob { ">" } else { " " };
                format!("{mark} {}: {option}", at.name)
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Line::Notes | Line::Camera | Line::Keys | Line::Refused => unreachable!("told above"),
    }
}

pub(crate) fn noted(i18n: &I18n, notes: &Notes) -> String {
    notes
        .0
        .iter()
        .map(|note| match note {
            Note::Worded(key) => i18n.get(key).to_owned(),
            Note::Filled(key, blanks) => {
                let blanks: Vec<(&str, &dyn std::fmt::Display)> = blanks
                    .iter()
                    .map(|(blank, said)| (*blank, said as &dyn std::fmt::Display))
                    .collect();
                i18n.fmt(key, &blanks)
            }
            Note::Said(said) => said.clone(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[allow(clippy::too_many_arguments)]
fn paint(
    i18n: Res<I18n>,
    focus: Res<Focus>,
    gaze: Res<Gaze>,
    zoom: Res<PixelZoom>,
    turning: Res<Turning>,
    refused: Res<Refused>,
    exhibits: Query<(&Exhibit, Ref<Shown>, Option<&Notes>)>,
    mut boards: Query<&mut Node, With<Board>>,
    mut lines: Query<(&Line, &mut Text, &mut Node), Without<Board>>,
) {
    let focused = focus.0.and_then(|entity| exhibits.get(entity).ok());
    let moved = focused
        .as_ref()
        .is_some_and(|(_, shown, _)| shown.is_changed());
    if !(moved
        || focus.is_changed()
        || gaze.is_changed()
        || zoom.is_changed()
        || turning.is_changed()
        || refused.is_changed()
        || i18n.is_changed())
    {
        return;
    }
    let display = match focused.is_some() {
        true => Display::Flex,
        false => Display::None,
    };
    for mut board in &mut boards {
        if board.display != display {
            board.display = display;
        }
    }
    let shown = focused
        .as_ref()
        .map(|(exhibit, shown, _)| (*exhibit, &**shown));
    let notes = focused.as_ref().and_then(|(_, _, notes)| *notes);
    // To a hundredth: a trackpad leaves the free zoom anywhere between.
    let zoomed = (zoom.between.unwrap_or(zoom.level as f32) * 100.0).round() / 100.0;
    for (what, mut text, mut node) in &mut lines {
        let words = match what {
            Line::Refused => refused
                .0
                .iter()
                .map(|(table, why)| format!("{table}: {why}"))
                .collect::<Vec<_>>()
                .join("\n"),
            _ => told(&i18n, *what, &gaze, zoomed, shown, notes, turning.0),
        };
        // Only some wings have notes, and an empty line still took a row.
        let display = match words.is_empty() && matches!(what, Line::Notes | Line::Refused) {
            true => Display::None,
            false => Display::Flex,
        };
        if node.display != display {
            node.display = display;
        }
        if text.0 != words {
            text.0 = words;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::museum::Knob;

    #[test]
    fn speed_stays_between_a_quarter_and_four() {
        let mut speed = 1.0;
        for _ in 0..10 {
            speed = faster(speed, 1);
        }
        assert_eq!(speed, FASTEST);
        for _ in 0..10 {
            speed = faster(speed, -1);
        }
        assert_eq!(speed, SLOWEST);
        assert_eq!(faster(1.0, 1), 2.0);
        assert_eq!(faster(1.0, -1), 0.5);
    }

    #[test]
    fn a_frame_step_pauses_first() {
        let mut shown = Shown::turning(4, ["walk", "run"]);
        apply(&mut shown, Ask::Step, 0);
        apply(&mut shown, Ask::Step, 0);
        assert!(shown.paused);
        assert_eq!(shown.step, 2);
        apply(&mut shown, Ask::Pause, 0);
        assert!(!shown.paused);
    }

    #[test]
    fn clips_wrap_and_a_still_has_none_to_pick() {
        let mut shown = Shown::turning(4, ["walk", "run", "idle"]);
        apply(&mut shown, Ask::Clip(-1), 0);
        assert_eq!(shown.clip_name(), Some("idle"));
        apply(&mut shown, Ask::Clip(1), 0);
        assert_eq!(shown.clip, 0);
        let mut still = Shown::still();
        apply(&mut still, Ask::Clip(1), 0);
        assert_eq!(still.clip, 0);
    }

    #[test]
    fn a_knob_turns_through_its_options() {
        let mut shown = Shown::still();
        shown.knobs = vec![
            Knob {
                name: "season".into(),
                options: vec!["spring".into(), "summer".into()],
                at: 0,
            },
            Knob {
                name: "stage".into(),
                options: vec!["sapling".into(), "grown".into(), "old".into()],
                at: 0,
            },
        ];
        apply(&mut shown, Ask::Set(-1), 1);
        assert_eq!(shown.knob("stage"), Some(2));
        assert_eq!(shown.knob("season"), Some(0));
        apply(&mut shown, Ask::Set(1), 7);
        assert_eq!(shown.knob("stage"), Some(2));
    }

    #[test]
    fn every_line_is_told_for_a_still() {
        let i18n = crate::i18n::english();
        let exhibit = Exhibit {
            wing: crate::museum::Wing::Flora,
            n: 0,
            name: "Stone".into(),
            slug: "stone".into(),
            sheet: String::new(),
        };
        let shown = Shown::still();
        for what in [
            Line::Name,
            Line::Wing,
            Line::Sheet,
            Line::Facing,
            Line::Clip,
            Line::Speed,
            Line::PlayWord,
            Line::Camera,
            Line::Keys,
        ] {
            let words = told(
                &i18n,
                what,
                &Gaze::default(),
                3.0,
                Some((&exhibit, &shown)),
                None,
                0,
            );
            assert!(!words.is_empty(), "{what:?}");
            assert!(!words.contains("{{"), "{what:?}: {words}");
        }
    }

    use crate::front::Way;
    use crate::museum::Wing;
    use std::time::Duration;

    /// The panel as a player has it, over a focused exhibit with clips and
    /// knobs, one beside it in its wing, and one in the next.
    fn hall() -> (App, [Entity; 3]) {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(Way::Museum)
            .insert_resource(crate::i18n::english())
            .init_resource::<Time>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Focus>()
            .init_resource::<Gaze>()
            .init_resource::<PixelZoom>()
            .add_message::<Asked>()
            .add_systems(Update, crate::museum::spin.run_if(open))
            .add_plugins(PanelPlugin);
        let exhibit = |wing, n| Exhibit {
            wing,
            n,
            name: format!("{wing:?} {n}"),
            slug: String::new(),
            sheet: String::new(),
        };
        let mut shown = Shown::turning(4, ["walk", "run", "idle"]);
        shown.knobs = vec![
            Knob {
                name: "season".into(),
                options: vec!["spring".into(), "summer".into()],
                at: 0,
            },
            Knob {
                name: "stage".into(),
                options: vec!["sapling".into(), "grown".into(), "old".into()],
                at: 0,
            },
        ];
        let mut spawn = |wing, n| {
            app.world_mut()
                .spawn((exhibit(wing, n), shown.clone()))
                .id()
        };
        let all = [
            spawn(Wing::Beasts, 0),
            spawn(Wing::Beasts, 1),
            spawn(Wing::Minions, 0),
        ];
        app.world_mut().resource_mut::<Focus>().0 = Some(all[0]);
        app.update();
        (app, all)
    }

    fn press(app: &mut App, keys: &[KeyCode]) {
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        for key in keys {
            input.press(*key);
        }
        app.update();
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.release_all();
        input.clear();
    }

    /// The panel's own button for `ask`, pressed as the pointer presses it.
    fn click(app: &mut App, ask: Ask) {
        let button = app
            .world_mut()
            .query::<(Entity, &Press)>()
            .iter(app.world())
            .find(|(_, press)| press.0 == ask)
            .map(|(button, _)| button)
            .unwrap_or_else(|| panic!("no button for {ask:?}"));
        app.world_mut().entity_mut(button).insert(Pointed::Pressed);
        app.update();
        app.world_mut().entity_mut(button).insert(Pointed::None);
        app.update();
    }

    fn shown(app: &App, of: Entity) -> Shown {
        app.world().get::<Shown>(of).unwrap().clone()
    }

    type Check = fn(&Shown) -> bool;

    /// Each key and the button beside it, and what either does to the
    /// focused exhibit.
    const ASKED: [(Ask, &[KeyCode], Check); 11] = [
        (Ask::Turn(-1), &[KeyCode::KeyQ], |s| s.facing == 3),
        (Ask::Turn(1), &[KeyCode::KeyE], |s| s.facing == 1),
        (Ask::Spin, &[KeyCode::KeyR], |s| s.spinning),
        (Ask::Pause, &[KeyCode::Space], |s| s.paused && s.step == 0),
        (Ask::Step, &[KeyCode::Period], |s| s.paused && s.step == 1),
        (Ask::Clip(-1), &[KeyCode::BracketLeft], |s| {
            s.clip_name() == Some("idle")
        }),
        (Ask::Clip(1), &[KeyCode::BracketRight], |s| {
            s.clip_name() == Some("run")
        }),
        (
            Ask::Speed(-1),
            &[KeyCode::Minus, KeyCode::NumpadSubtract],
            |s| s.speed == 0.5,
        ),
        (Ask::Speed(1), &[KeyCode::Equal, KeyCode::NumpadAdd], |s| {
            s.speed == 2.0
        }),
        (Ask::Set(-1), &[KeyCode::KeyJ], |s| {
            s.knob("season") == Some(1)
        }),
        (Ask::Set(1), &[KeyCode::KeyL], |s| {
            s.knob("season") == Some(1)
        }),
    ];

    #[test]
    fn every_key_and_its_button_reach_the_focused_exhibit_alone() {
        for (ask, keys, check) in ASKED {
            let pressings = keys
                .iter()
                .map(|key| (format!("{key:?}"), Some(*key)))
                .chain([(format!("the {ask:?} button"), None)]);
            for (by, key) in pressings {
                let (mut app, [focused, beside, elsewhere]) = hall();
                let was = shown(&app, beside);
                match key {
                    Some(key) => press(&mut app, &[key]),
                    None => click(&mut app, ask),
                }
                let now = shown(&app, focused);
                assert!(check(&now), "{by}: {now:?}");
                assert_eq!(shown(&app, beside), was, "{by} reached the wing");
                assert_eq!(shown(&app, elsewhere), was, "{by} reached another");
            }
        }
    }

    #[test]
    fn shift_turns_and_spins_the_whole_wing_and_no_other() {
        let (mut app, [focused, beside, elsewhere]) = hall();
        press(&mut app, &[KeyCode::ShiftLeft, KeyCode::KeyE]);
        press(&mut app, &[KeyCode::ShiftRight, KeyCode::KeyR]);
        for exhibit in [focused, beside] {
            let shown = shown(&app, exhibit);
            assert_eq!((shown.facing, shown.spinning), (1, true));
        }
        let other = shown(&app, elsewhere);
        assert_eq!((other.facing, other.spinning), (0, false));
        press(&mut app, &[KeyCode::ShiftLeft, KeyCode::Space]);
        assert!(shown(&app, focused).paused);
        assert!(!shown(&app, beside).paused, "only a turn and a spin spread");
    }

    #[test]
    fn a_spin_turns_on_its_own_until_paused() {
        let (mut app, [focused, ..]) = hall();
        press(&mut app, &[KeyCode::KeyR]);
        let tick = |app: &mut App| {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_secs_f32(crate::museum::SPIN));
            app.update();
        };
        tick(&mut app);
        tick(&mut app);
        assert_eq!(shown(&app, focused).facing, 2);
        press(&mut app, &[KeyCode::Space]);
        tick(&mut app);
        assert_eq!(shown(&app, focused).facing, 2);
    }

    #[test]
    fn n_and_its_button_hand_j_and_l_the_next_knob() {
        for next in [None, Some(KeyCode::KeyN)] {
            let (mut app, [focused, ..]) = hall();
            match next {
                Some(key) => press(&mut app, &[key]),
                None => click(&mut app, Ask::Knob),
            }
            assert_eq!(app.world().resource::<Turning>().0, 1);
            press(&mut app, &[KeyCode::KeyL]);
            let shown = shown(&app, focused);
            assert_eq!(shown.knob("stage"), Some(1));
            assert_eq!(shown.knob("season"), Some(0));
            press(&mut app, &[KeyCode::KeyN]);
            assert_eq!(app.world().resource::<Turning>().0, 0, "round again");
        }
    }

    #[test]
    fn the_camera_button_trades_the_cameras() {
        let (mut app, _) = hall();
        click(&mut app, Ask::Lens);
        assert_eq!(app.world().resource::<Gaze>().lens, Lens::Free);
        click(&mut app, Ask::Lens);
        assert_eq!(app.world().resource::<Gaze>().lens, Lens::Fixed);
    }

    #[test]
    fn the_report_button_asks_as_f_does() {
        let (mut app, _) = hall();
        click(&mut app, Ask::Report);
        let asked = app
            .world_mut()
            .resource_mut::<Messages<Asked>>()
            .drain()
            .count();
        assert_eq!(asked, 1);
    }

    #[test]
    fn the_panel_shows_what_the_keys_did() {
        let (mut app, _) = hall();
        let told = |app: &mut App, what: Line| {
            app.world_mut()
                .query::<(&Line, &Text)>()
                .iter(app.world())
                .find(|(line, _)| **line == what)
                .map(|(_, text)| text.0.clone())
                .unwrap()
        };
        let english = crate::i18n::english();
        assert_eq!(told(&mut app, Line::PlayWord), english.get(museum::PAUSE));
        press(&mut app, &[KeyCode::Space]);
        assert_eq!(told(&mut app, Line::PlayWord), english.get(museum::PLAY));
        press(&mut app, &[KeyCode::Equal]);
        assert!(told(&mut app, Line::Speed).contains('2'));
    }
}
