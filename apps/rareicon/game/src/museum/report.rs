//! "Something looks wrong" from the panel, kept with what was on screen.
//!
//! Natively, where the museum is mostly visited, each report is one JSON line
//! appended to `museum-reports.jsonl` beside the kept options, and the player
//! is told where it is so it can be attached. In a browser it goes the way
//! `crate::report` sends frame times: by the page, as whoever is signed in
//! there, as a product event triage reads beside them.

use std::sync::{Arc, Mutex, PoisonError};

use bevy::prelude::*;
use bevy::text::FontSize;
use kbve_i18n::I18n;
use serde::Serialize;

use super::{Exhibit, Focus, Hall, Shown, open};
use crate::actor::camera::{CameraAnchor, PixelZoom};
use crate::i18n::keys::museum;
use crate::ui::theme;

/// The panel's button and the F key both ask through this.
#[derive(Message, Debug, Clone, Copy, Default)]
pub struct Asked;

/// The product event's name, one spelling for triage to group by.
const NAME: &str = "museum_report";

/// Seconds the answer stays on screen; long enough to copy a path from.
const SAID_FOR: f32 = 8.0;

#[derive(Resource, Clone, Debug)]
enum Sink {
    #[cfg(target_arch = "wasm32")]
    Page(String),
    #[cfg(not(target_arch = "wasm32"))]
    File(std::path::PathBuf),
}

/// What became of a report, answered after the frame that asked.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Outcome {
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    Sent,
    #[cfg(not(target_arch = "wasm32"))]
    Saved(String),
    Off,
    Nothing,
}

#[derive(Resource, Default, Clone)]
struct Answers(Arc<Mutex<Vec<Outcome>>>);

impl Answers {
    fn put(&self, outcome: Outcome) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(outcome);
    }

    fn take(&self) -> Vec<Outcome> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[derive(Component)]
struct Said(f32);

/// Flat, because the service keeps an `extra` value one level deep and turns
/// anything nested into a string.
#[derive(Serialize, Debug, PartialEq)]
struct Report {
    wing: String,
    n: usize,
    exhibit: String,
    slug: String,
    sheet: String,
    facing: u8,
    facings: u8,
    clip: String,
    speed: f32,
    paused: bool,
    spinning: bool,
    knobs: String,
    zoom: u32,
    zoom_shown: f32,
    camera_x: f32,
    camera_y: f32,
    renderer: String,
}

impl Report {
    fn of(
        exhibit: &Exhibit,
        shown: &Shown,
        zoom: Option<&PixelZoom>,
        camera: Vec2,
        renderer: String,
    ) -> Self {
        Report {
            wing: format!("{:?}", exhibit.wing),
            n: exhibit.n,
            exhibit: exhibit.name.clone(),
            slug: exhibit.slug.clone(),
            sheet: exhibit.sheet.clone(),
            facing: shown.facing,
            facings: shown.facings,
            clip: shown.clip_name().unwrap_or_default().to_string(),
            speed: shown.speed,
            paused: shown.paused,
            spinning: shown.spinning,
            knobs: shown
                .knobs
                .iter()
                .map(|knob| {
                    let at = knob.options.get(knob.at).map_or("", String::as_str);
                    format!("{}={at}", knob.name)
                })
                .collect::<Vec<_>>()
                .join(";"),
            zoom: zoom.map_or(0, |zoom| zoom.level),
            zoom_shown: zoom.map_or(0.0, |zoom| zoom.shown),
            camera_x: camera.x,
            camera_y: camera.y,
            renderer,
        }
    }
}

#[derive(Serialize)]
struct Event<'a> {
    project: &'static str,
    platform: &'static str,
    release: &'a str,
    name: &'static str,
    url: &'static str,
    extra: &'a Report,
}

fn event<'a>(platform: &'static str, release: &'a str, report: &'a Report) -> Event<'a> {
    Event {
        project: "rareicon",
        platform,
        release,
        name: NAME,
        url: "/play",
        extra: report,
    }
}

/// What the page posts: the collector's batch of one.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn body(release: &str, report: &Report) -> Option<String> {
    serde_json::to_string(&serde_json::json!({ "events": [event("web", release, report)] })).ok()
}

/// One line of the local file: the same event the page would post, so a
/// report attached by hand reads the same to triage.
#[cfg(not(target_arch = "wasm32"))]
fn line(release: &str, report: &Report) -> Option<String> {
    serde_json::to_string(&event("desktop", release, report)).ok()
}

fn release() -> String {
    crate::dev::asked("release").unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string())
}

pub struct ReportPlugin;

impl Plugin for ReportPlugin {
    fn build(&self, app: &mut App) {
        if let Some(sink) = asked() {
            app.insert_resource(sink);
        }
        app.add_message::<Asked>()
            .init_resource::<Answers>()
            .add_systems(Update, (key, answer, say, fade).chain().run_if(open));
    }
}

/// Only where the page names somewhere: a local page sends nothing.
#[cfg(target_arch = "wasm32")]
fn asked() -> Option<Sink> {
    crate::dev::asked("feedback")
        .filter(|url| url.starts_with("https://"))
        .map(Sink::Page)
}

#[cfg(all(not(target_arch = "wasm32"), not(test)))]
fn asked() -> Option<Sink> {
    Some(Sink::File(
        dirs::config_dir()?
            .join("rareicon")
            .join("museum-reports.jsonl"),
    ))
}

/// A suite never writes to the player's own file.
#[cfg(all(not(target_arch = "wasm32"), test))]
fn asked() -> Option<Sink> {
    None
}

#[cfg(target_arch = "wasm32")]
fn renderer(_adapter: Option<&bevy::render::renderer::RenderAdapterInfo>) -> String {
    crate::dev::asked("renderer").unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
fn renderer(adapter: Option<&bevy::render::renderer::RenderAdapterInfo>) -> String {
    adapter.map_or_else(String::new, |adapter| {
        format!("{:?} {}", adapter.backend, adapter.name).to_lowercase()
    })
}

fn key(keys: Res<ButtonInput<KeyCode>>, mut asked: MessageWriter<Asked>) {
    if keys.just_pressed(KeyCode::KeyF) {
        asked.write(Asked);
    }
}

fn answer(
    mut asked: MessageReader<Asked>,
    focus: Res<Focus>,
    exhibits: Query<(&Exhibit, &Shown)>,
    anchor: Query<&CameraAnchor>,
    zoom: Option<Res<PixelZoom>>,
    adapter: Option<Res<bevy::render::renderer::RenderAdapterInfo>>,
    sink: Option<Res<Sink>>,
    answers: Res<Answers>,
) {
    if asked.read().count() == 0 {
        return;
    }
    let Some((exhibit, shown)) = focus.0.and_then(|entity| exhibits.get(entity).ok()) else {
        answers.put(Outcome::Nothing);
        return;
    };
    let camera = anchor.iter().next().map_or(Vec2::ZERO, |anchor| anchor.0);
    let report = Report::of(
        exhibit,
        shown,
        zoom.as_deref(),
        camera,
        renderer(adapter.as_deref()),
    );
    let Some(sink) = sink else {
        info!("museum report, kept nowhere: {report:?}");
        answers.put(Outcome::Off);
        return;
    };
    keep(&sink, &release(), &report, answers.clone());
}

/// Only as somebody: the page drops a guest's report without a word, so the
/// game asks first rather than thank a guest for nothing.
#[cfg(all(target_arch = "wasm32", feature = "net"))]
fn keep(sink: &Sink, release: &str, report: &Report, answers: Answers) {
    let Sink::Page(url) = sink.clone();
    let Some(body) = body(release, report) else {
        answers.put(Outcome::Off);
        return;
    };
    wasm_bindgen_futures::spawn_local(async move {
        if crate::page::token().await.is_some() {
            crate::page::report(&url, &body);
            answers.put(Outcome::Sent);
        } else {
            answers.put(Outcome::Off);
        }
    });
}

#[cfg(all(target_arch = "wasm32", not(feature = "net")))]
fn keep(sink: &Sink, release: &str, report: &Report, answers: Answers) {
    let Sink::Page(url) = sink;
    match body(release, report) {
        Some(body) => {
            crate::page::report(url, &body);
            answers.put(Outcome::Sent);
        }
        None => answers.put(Outcome::Off),
    }
}

/// Appended off the frame, one line at a time, so two reports in flight never
/// interleave within a line.
#[cfg(not(target_arch = "wasm32"))]
fn keep(sink: &Sink, release: &str, report: &Report, answers: Answers) {
    use std::io::Write;

    static WRITING: Mutex<()> = Mutex::new(());

    let Sink::File(file) = sink.clone();
    let Some(line) = line(release, report) else {
        answers.put(Outcome::Off);
        return;
    };
    std::thread::spawn(move || {
        let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
        let written = file
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| {
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&file)
            })
            .and_then(|mut out| writeln!(out, "{line}"));
        match written {
            Ok(()) => answers.put(Outcome::Saved(file.display().to_string())),
            Err(error) => {
                warn!(
                    "could not keep a museum report in {}: {error}",
                    file.display()
                );
                answers.put(Outcome::Off);
            }
        }
    });
}

fn told(i18n: &I18n, outcome: &Outcome) -> String {
    match outcome {
        Outcome::Sent => i18n.get(museum::REPORT_SENT).to_string(),
        #[cfg(not(target_arch = "wasm32"))]
        Outcome::Saved(path) => {
            let path: &dyn std::fmt::Display = path;
            i18n.fmt(museum::REPORT_SAVED, &[("path", path)])
        }
        Outcome::Off => i18n.get(museum::REPORT_OFF).to_string(),
        Outcome::Nothing => i18n.get(museum::REPORT_NOTHING).to_string(),
    }
}

fn say(
    answers: Res<Answers>,
    i18n: Res<I18n>,
    said: Query<Entity, With<Said>>,
    mut commands: Commands,
) {
    let Some(outcome) = answers.take().pop() else {
        return;
    };
    for entity in &said {
        commands.entity(entity).despawn();
    }
    let kept = !matches!(outcome, Outcome::Off | Outcome::Nothing);
    commands.spawn((
        Hall,
        Said(SAID_FOR),
        Text::new(told(&i18n, &outcome)),
        TextFont {
            font_size: FontSize::Px(14.0),
            ..default()
        },
        TextColor(if kept { theme::ACCENT } else { theme::INK }),
        TextShadow {
            offset: Vec2::splat(1.0),
            color: theme::SHADOW,
        },
        TextLayout::justify(Justify::Center),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(14.0),
            width: Val::Percent(100.0),
            ..default()
        },
        GlobalZIndex(theme::MENU_LAYER - 1),
    ));
}

fn fade(time: Res<Time>, mut said: Query<(Entity, &mut Said)>, mut commands: Commands) {
    for (entity, mut left) in &mut said {
        left.0 -= time.delta_secs();
        if left.0 <= 0.0 {
            commands.entity(entity).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::front::Way;
    use crate::museum::{Knob, Wing};

    fn exhibit() -> Exhibit {
        Exhibit {
            wing: Wing::Beasts,
            n: 3,
            name: "Wolf".into(),
            slug: "wolf".into(),
            sheet: "fauna/wolf.png".into(),
        }
    }

    fn shown() -> Shown {
        let mut shown = Shown::turning(8, ["idle", "walk"]);
        shown.facing = 5;
        shown.clip = 1;
        shown.paused = true;
        shown.knobs.push(Knob {
            name: "season".into(),
            options: vec!["summer".into(), "winter".into()],
            at: 1,
        });
        shown
    }

    fn report() -> Report {
        Report::of(
            &exhibit(),
            &shown(),
            None,
            Vec2::new(12.0, -65_600.0),
            "webgl2".into(),
        )
    }

    fn holds_what_was_on_screen(event: &serde_json::Value) {
        assert_eq!(event["project"], "rareicon");
        assert_eq!(event["name"], NAME);
        assert_eq!(event["release"], "0.1.40");
        let extra = event["extra"].as_object().unwrap();
        assert_eq!(extra["wing"], "Beasts");
        assert_eq!(extra["slug"], "wolf");
        assert_eq!(extra["sheet"], "fauna/wolf.png");
        assert_eq!(extra["facing"], 5);
        assert_eq!(extra["facings"], 8);
        assert_eq!(extra["clip"], "walk");
        assert_eq!(extra["paused"], true);
        assert_eq!(extra["knobs"], "season=winter");
        assert_eq!(extra["renderer"], "webgl2");
        assert_eq!(extra["camera_y"], -65_600.0);
        assert!(
            extra
                .values()
                .all(|value| !value.is_object() && !value.is_array()),
            "the service flattens nested values to strings"
        );
        assert!(extra.len() <= 32, "the service keeps 32 keys of extra");
    }

    #[test]
    fn a_posted_report_is_one_product_event_with_what_was_on_screen() {
        let body = body("0.1.40", &report()).expect("a body");
        let parsed: serde_json::Value = serde_json::from_str(&body).unwrap();
        let events = parsed["events"].as_array().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["platform"], "web");
        holds_what_was_on_screen(&events[0]);
    }

    #[test]
    fn a_kept_report_is_one_line_of_the_same_event() {
        let line = line("0.1.40", &report()).expect("a line");
        assert!(!line.contains('\n'));
        let event: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(event["platform"], "desktop");
        holds_what_was_on_screen(&event);
    }

    fn hall() -> App {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(Way::Museum)
            .insert_resource(crate::i18n::english())
            .init_resource::<Time>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Focus>()
            .add_plugins(ReportPlugin);
        app
    }

    fn said(app: &mut App) -> Vec<String> {
        app.world_mut()
            .query_filtered::<&Text, With<Said>>()
            .iter(app.world())
            .map(|text| text.0.clone())
            .collect()
    }

    fn focus_on_a_wolf(app: &mut App) {
        let wolf = app.world_mut().spawn((exhibit(), shown())).id();
        app.world_mut().resource_mut::<Focus>().0 = Some(wolf);
    }

    #[test]
    fn f_appends_a_line_and_says_where() {
        let dir = std::env::temp_dir().join(format!("rareicon-museum-{}", std::process::id()));
        let file = dir.join("museum-reports.jsonl");
        let _ = std::fs::remove_file(&file);
        let mut app = hall();
        app.insert_resource(Sink::File(file.clone()));
        focus_on_a_wolf(&mut app);
        for _ in 0..2 {
            app.world_mut().write_message(Asked);
            app.update();
        }
        let mut waited = 0;
        while std::fs::read_to_string(&file).map_or(0, |text| text.lines().count()) < 2 {
            assert!(waited < 200, "the reports were never written");
            std::thread::sleep(std::time::Duration::from_millis(10));
            waited += 1;
        }
        app.update();
        let text = std::fs::read_to_string(&file).unwrap();
        for line in text.lines() {
            let event: serde_json::Value = serde_json::from_str(line).unwrap();
            assert_eq!(event["extra"]["slug"], "wolf");
        }
        let english = crate::i18n::english();
        let path = file.display().to_string();
        let path: &dyn std::fmt::Display = &path;
        assert_eq!(
            said(&mut app),
            [english.fmt(museum::REPORT_SAVED, &[("path", path)])]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn with_nowhere_to_keep_it_the_player_is_told_so() {
        let mut app = hall();
        focus_on_a_wolf(&mut app);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyF);
        app.update();
        let english = crate::i18n::english();
        assert_eq!(said(&mut app), [english.get(museum::REPORT_OFF)]);
    }

    #[test]
    fn nothing_in_focus_asks_for_an_exhibit() {
        let mut app = hall();
        app.world_mut().write_message(Asked);
        app.update();
        let english = crate::i18n::english();
        assert_eq!(said(&mut app), [english.get(museum::REPORT_NOTHING)]);
    }
}
