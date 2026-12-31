//! `RENTEARTH_COSTS=<port>` serves what the frame is costing on
//! `127.0.0.1:<port>`, as JSON, for whoever is tuning it while someone else
//! plays: `/` is the last seconds' frame times and the main world's share of
//! them, a POST to `/sweep` starts a sweep and `/` then carries its findings.
//! It answers only this run's token ([`door`](super::door)), left beside the
//! log: `curl -H @<log's name>.token 127.0.0.1:<port>/`.
//!
//! And it keeps a log, a line a second, of the same with where the player
//! stood, where the eye looked and what each of the renderer's passes took:
//! written to `RENTEARTH_COSTS_LOG` (or `rentearth-costs.jsonl` in the
//! temporary folder), its last ten minutes at `/log`, and at `/profile` each
//! pass's mean and worst second over the whole of it, so a play through is a
//! profile and not one reading.
//!
//! Beside the log is the hitch log (the log's name with `.hitches.jsonl`):
//! a line for each frame whose main world worked past `RENTEARTH_HITCH_MS`
//! (4 by default) or that took past [`LONG`], with where the player stood
//! and looked, how fast it went and turned, the pipelines built, a cause,
//! and the systems that took most of it. `/hitches` sums them by cause and
//! by place. Each run's logs are kept a week, by when it began, in the cache folder.
//!
//! Built with `--features profile`, every system's own time is in the log
//! and the profile too, a frame's worth summed over the threads it ran on:
//! bevy then opens a span round each system, and [`layer`] times them.
//!
//! A sweep draws the world without each of its parts in turn, a second or so
//! apiece, and reports what the frame saved: Metal has no timestamps to time
//! a pass by, so a part's cost is found by taking it away. What a part saves
//! is not quite what it costs (the sea drawn without the ground under it is
//! not the same sea), and under the display's own pace nothing shows at all,
//! which the report says when it is so.

use std::collections::{BTreeMap, VecDeque};
use std::fs::File;
use std::io::Write;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use bevy::diagnostic::DiagnosticsStore;
use bevy::prelude::*;
use bevy::render::diagnostic::RenderDiagnosticsPlugin;
use bevy::render::render_resource::{CachedPipelineState, PipelineCache, PipelineDescriptor};
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::window::PrimaryWindow;
use serde_json::json;

use super::door::{Door, Refusal};
use crate::actors::camera::{Followed, Orbit};
use crate::actors::figure::Figure;
use crate::world::clouds::Sky;
use crate::world::ocean::Water;
use crate::world::sky::{Day, Shadowless};
use crate::world::terrain::Ground;

/// Frames the live reading is taken over.
const KEPT: usize = 240;
/// Seconds a sweep lets the frame settle after a change, and then times it.
const SETTLE: f32 = 0.5;
const TIMED: f32 = 1.5;
const REPORT_EVERY: f32 = 0.5;
/// Seconds between lines of the log, and lines of it kept to serve.
const LOG_EVERY: f32 = 1.0;
const LOG_KEPT: usize = 600;

pub struct CostsPlugin;

impl Plugin for CostsPlugin {
    fn build(&self, app: &mut App) {
        // Counted whether or not costs are served: the loading screen says it.
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render.add_systems(Render, count_pipelines.in_set(RenderSystems::Cleanup));
        }
        // `RENTEARTH_HIDE=clouds,sea,...` leaves those parts of a sweep undrawn
        // for the whole run, for a bench to time the frame without them.
        if let Some(named) = crate::base::dev::get("RENTEARTH_HIDE") {
            let parts: Vec<Part> = Part::ALL
                .into_iter()
                .filter(|part| named.split(',').any(|name| name.trim() == part.name()))
                .collect();
            app.add_systems(Update, move |mut drawn: Query<Drawn, Of>| {
                for (_, mut visibility, clouds, sea, ground, person, fill, lamp, piece) in
                    &mut drawn
                {
                    let hidden = parts.iter().any(|part| match part {
                        Part::Clouds => clouds,
                        Part::Sea => sea,
                        Part::Ground => ground,
                        Part::People => person,
                        Part::Fills => fill,
                        Part::Lamps => lamp,
                        Part::City => piece,
                        Part::Shadows => false,
                    });
                    if hidden && *visibility != Visibility::Hidden {
                        *visibility = Visibility::Hidden;
                    }
                }
            });
        }
        let Some(port) =
            crate::base::dev::get("RENTEARTH_COSTS").and_then(|v| v.parse::<u16>().ok())
        else {
            return;
        };
        let path = crate::base::dev::get("RENTEARTH_COSTS_LOG")
            .map(PathBuf::from)
            .unwrap_or_else(session);
        let shared = Shared::default();
        match open(port, &path) {
            Ok((listener, door, folder)) => {
                let served = shared.clone();
                std::thread::spawn(move || serve(listener, door, folder, served));
                info!(
                    "costs: http://127.0.0.1:{port}/ and /sweep, for the token in {}",
                    path.with_extension("token").display()
                );
            }
            Err(error) => {
                warn!("costs: port {port} not opened: {error}");
                return;
            }
        }
        let file = File::create(&path)
            .inspect_err(|error| warn!("costs: {} not written: {error}", path.display()))
            .ok();
        info!("costs: logging to {}", path.display());
        app.add_plugins(RenderDiagnosticsPlugin)
            .insert_resource(shared)
            .insert_resource(Log { file, ..default() })
            .insert_resource(Frames {
                hitches: File::create(path.with_extension("hitches.jsonl")).ok(),
                hitch: crate::base::dev::get("RENTEARTH_HITCH_MS")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(HITCH),
                ..default()
            })
            .init_resource::<Sweep>()
            .init_resource::<Shadowless>()
            .add_systems(First, begin)
            .add_systems(Last, end)
            .add_systems(Update, (sweep, report, log).chain());
    }
}

/// This run's log: `rentearth/sessions/<seconds since 1970>.jsonl` in the
/// cache folder, so runs can be set beside one another.
fn session() -> std::path::PathBuf {
    let began = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let Some(sessions) = dirs::cache_dir().map(|cache| cache.join("rentearth/sessions")) else {
        return std::env::temp_dir().join("rentearth-costs.jsonl");
    };
    let _ = std::fs::create_dir_all(&sessions);
    prune(&sessions, KEEP);
    sessions.join(format!("{began}.jsonl"))
}

/// How long a session's logs are kept.
const KEEP: std::time::Duration = std::time::Duration::from_secs(7 * 24 * 60 * 60);

fn prune(dir: &std::path::Path, keep: std::time::Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|at| at.elapsed().ok())
            .is_some_and(|age| age > keep);
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Pipelines built and ready, counted by the render world each frame.
pub(crate) static PIPELINES: AtomicUsize = AtomicUsize::new(0);

/// The names of the pipelines that became ready since the main world last
/// took them, for the hitch log.
static BUILT: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn count_pipelines(cache: Res<PipelineCache>, mut seen: Local<Vec<bool>>) {
    let mut ready = 0;
    let mut built = Vec::new();
    for (n, pipeline) in cache.pipelines().enumerate() {
        if seen.len() <= n {
            seen.push(false);
        }
        if matches!(pipeline.state, CachedPipelineState::Ok(_)) {
            ready += 1;
            if !seen[n] {
                seen[n] = true;
                built.push(named(&pipeline.descriptor));
            }
        }
    }
    PIPELINES.store(ready, Ordering::Relaxed);
    if !built.is_empty() {
        BUILT.lock().unwrap().extend(built);
    }
}

fn named(descriptor: &PipelineDescriptor) -> String {
    let label = match descriptor {
        PipelineDescriptor::RenderPipelineDescriptor(d) => &d.label,
        PipelineDescriptor::ComputePipelineDescriptor(d) => &d.label,
        PipelineDescriptor::MeshPipelineDescriptor(d) => &d.label,
    };
    label.as_deref().unwrap_or("unnamed").to_string()
}

/// Milliseconds each system has run for since last asked, by its name.
static SYSTEMS: Mutex<BTreeMap<String, f64>> = Mutex::new(BTreeMap::new());
/// And this frame alone, for the hitch log.
static THIS_FRAME: Mutex<BTreeMap<String, f64>> = Mutex::new(BTreeMap::new());
/// Milliseconds of the main world's work past which a frame is a hitch:
/// half a 120 Hz frame, unless `RENTEARTH_HITCH_MS` says otherwise.
const HITCH: f32 = 4.0;
/// Milliseconds past which a whole frame is a hitch however little the main
/// world did in it: a dropped frame at 60 Hz.
const LONG: f32 = 25.0;
/// Hitches kept to serve, and metres across a place they are summed by.
const HITCHES_KEPT: usize = 1000;
const PLACE: f32 = 20.0;

/// The layer that times bevy's `system` spans, for `LogPlugin`'s
/// `custom_layer`; none unless the costs are being served.
pub fn layer(_: &mut App) -> Option<bevy::log::BoxedLayer> {
    crate::base::dev::get("RENTEARTH_COSTS").map(|_| Box::new(Timed) as bevy::log::BoxedLayer)
}

struct Timed;
struct Named(String);
struct Entered(Instant);

impl bevy::log::tracing::field::Visit for Named {
    fn record_str(&mut self, field: &bevy::log::tracing::field::Field, value: &str) {
        if field.name() == "name" {
            self.0 = value.to_owned();
        }
    }

    fn record_debug(
        &mut self,
        field: &bevy::log::tracing::field::Field,
        value: &dyn std::fmt::Debug,
    ) {
        if field.name() == "name" {
            self.0 = format!("{value:?}").trim_matches('"').to_owned();
        }
    }
}

impl<S> bevy::log::tracing_subscriber::Layer<S> for Timed
where
    S: bevy::log::tracing::Subscriber
        + for<'a> bevy::log::tracing_subscriber::registry::LookupSpan<'a>,
{
    fn on_new_span(
        &self,
        attributes: &bevy::log::tracing::span::Attributes<'_>,
        id: &bevy::log::tracing::span::Id,
        context: bevy::log::tracing_subscriber::layer::Context<'_, S>,
    ) {
        if attributes.metadata().name() != "system" {
            return;
        }
        let mut named = Named(String::new());
        attributes.record(&mut named);
        if let Some(span) = context.span(id) {
            span.extensions_mut().insert(named);
        }
    }

    fn on_enter(
        &self,
        id: &bevy::log::tracing::span::Id,
        context: bevy::log::tracing_subscriber::layer::Context<'_, S>,
    ) {
        if let Some(span) = context.span(id) {
            let mut kept = span.extensions_mut();
            if kept.get_mut::<Named>().is_some() {
                kept.replace(Entered(Instant::now()));
            }
        }
    }

    fn on_exit(
        &self,
        id: &bevy::log::tracing::span::Id,
        context: bevy::log::tracing_subscriber::layer::Context<'_, S>,
    ) {
        let Some(span) = context.span(id) else { return };
        let mut kept = span.extensions_mut();
        let Some(Entered(at)) = kept.remove::<Entered>() else {
            return;
        };
        if let Some(Named(name)) = kept.get_mut::<Named>() {
            let took = at.elapsed().as_secs_f64() * 1000.0;
            *SYSTEMS.lock().unwrap().entry(name.clone()).or_default() += took;
            *THIS_FRAME.lock().unwrap().entry(name.clone()).or_default() += took;
        }
    }
}

#[derive(Default)]
struct Served {
    report: String,
    sweep_asked: bool,
    log: VecDeque<String>,
    profile: String,
    hitches: VecDeque<serde_json::Value>,
}

#[derive(Resource, Clone, Default)]
struct Shared(Arc<Mutex<Served>>);

/// The port, on this machine alone, whom it answers, and the folder of this
/// run's log, where its shots go.
fn open(port: u16, log: &Path) -> std::io::Result<(TcpListener, Door, PathBuf)> {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))?;
    let folder = std::path::absolute(log)?
        .parent()
        .map_or_else(|| Path::new("/").canonicalize(), Path::canonicalize)?;
    let door = Door::open(listener.local_addr()?.port(), &log.with_extension("token"))?;
    Ok((listener, door, folder))
}

fn serve(listener: TcpListener, door: Door, folder: PathBuf, shared: Shared) {
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(2)));
        let said = door
            .admit(&stream)
            .and_then(|path| answered(&shared, &folder, &path));
        let (status, body) = match said {
            Ok(body) => ("200 OK", body),
            Err((status, why)) => (status, json!({"ok": false, "error": why}).to_string()),
        };
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
    }
}

#[cfg_attr(not(feature = "drive"), allow(unused_variables))]
fn answered(shared: &Shared, folder: &Path, path: &str) -> Result<String, Refusal> {
    #[cfg(feature = "drive")]
    if let Some(body) = super::drive::answer(path, folder) {
        return Ok(body);
    }
    let mut served = shared.0.lock().unwrap();
    Ok(
        match path.split_once('?').map_or(path, |(route, _)| route) {
            "/" => served.report.clone(),
            "/log" => format!("[{}]", Vec::from_iter(served.log.iter().cloned()).join(",")),
            "/profile" => served.profile.clone(),
            "/hitches" => summed(&served.hitches).to_string(),
            "/sweep" => {
                served.sweep_asked = true;
                json!({"sweep": "asked; read / in fifteen seconds"}).to_string()
            }
            _ => return Err(("404 Not Found", "no such route")),
        },
    )
}

#[derive(Resource, Default)]
struct Frames {
    began: Option<Instant>,
    /// Where a hitch is written, a line each, and the work that makes one.
    hitches: Option<File>,
    hitch: f32,
    /// Pipelines ready at the last frame's end, and where the player stood
    /// and the eye faced then.
    pipelines: usize,
    was: Option<(Vec3, f32)>,
    /// Milliseconds each of the last frames took, and the main world's
    /// share of each.
    whole: VecDeque<f32>,
    main: VecDeque<f32>,
}

fn begin(mut frames: ResMut<Frames>) {
    frames.began = Some(Instant::now());
    THIS_FRAME.lock().unwrap().clear();
}

/// A frame whose main world worked longer than [`HITCH`], or that took
/// longer than [`LONG`], is a line in the hitch log. Its cause is `compile`
/// if pipelines were built for it (on macOS Bevy builds them on the render
/// thread, and the frame waits), `main` if the main world's work made it,
/// else `render`: the renderer, or the machine, or a covered window.
#[allow(clippy::too_many_arguments)]
fn end(
    time: Res<Time<Real>>,
    mut frames: ResMut<Frames>,
    orbit: Res<Orbit>,
    day: Option<Res<Day>>,
    shared: Res<Shared>,
    player: Query<&Transform, With<Followed>>,
) {
    let main = frames.began.map_or(0.0, |at| at.elapsed().as_secs_f32()) * 1000.0;
    let whole = time.delta_secs() * 1000.0;
    let ready = PIPELINES.load(Ordering::Relaxed);
    let built = ready.saturating_sub(frames.pipelines);
    let names = std::mem::take(&mut *BUILT.lock().unwrap());
    frames.pipelines = ready;
    let at = player.single().map(|p| p.translation).unwrap_or_default();
    let (speed, turning) = match frames.was.replace((at, orbit.yaw)) {
        Some((was, yaw)) if time.delta_secs() > 0.0 => (
            was.distance(at) / time.delta_secs(),
            (orbit.yaw - yaw).abs() / time.delta_secs(),
        ),
        _ => (0.0, 0.0),
    };
    // Past the budget and twice what a frame here usually takes: a slow
    // build's every frame is past any budget, and is no hitch.
    let usual = ranked(frames.main.iter().copied(), 0.5);
    let usual_whole = ranked(frames.whole.iter().copied(), 0.5);
    let busy = main > frames.hitch.max(usual * 2.0);
    let long = whole > LONG.max(usual_whole * 2.0);
    if (busy || long)
        && time.elapsed_secs() > 8.0
        && let Some(file) = frames.hitches.as_mut()
    {
        let mut took: Vec<(String, f64)> = THIS_FRAME
            .lock()
            .unwrap()
            .iter()
            .map(|(name, ms)| (name.clone(), *ms))
            .collect();
        took.sort_by(|a, b| b.1.total_cmp(&a.1));
        let cause = match (built > 0, busy) {
            (true, _) => "compile",
            (false, true) => "main",
            (false, false) => "render",
        };
        let line = json!({
            "t": hundredths(time.elapsed_secs()),
            "cause": cause,
            "main_ms": hundredths(main),
            "frame_ms": hundredths(whole),
            "pipelines_built": built,
            "pipelines": names.iter().take(12).collect::<Vec<_>>(),
            "at": [at.x.round(), at.y.round(), at.z.round()],
            "yaw": hundredths(orbit.yaw.rem_euclid(std::f32::consts::TAU)),
            "pitch": hundredths(orbit.pitch),
            "hour": day.map(|day| hundredths(day.hour)),
            "speed": hundredths(speed),
            "turning": hundredths(turning),
            "systems": took.iter().take(12).map(|(name, ms)| json!([name, hundredths(*ms as f32)])).collect::<Vec<_>>(),
        });
        let _ = writeln!(file, "{line}");
        let mut served = shared.0.lock().unwrap();
        served.hitches.push_back(line);
        if served.hitches.len() > HITCHES_KEPT {
            served.hitches.pop_front();
        }
    }
    let frames = &mut *frames;
    for (kept, value) in [(&mut frames.whole, whole), (&mut frames.main, main)] {
        kept.push_back(value);
        if kept.len() > KEPT {
            kept.pop_front();
        }
    }
}

/// The hitches so far, summed: how many of each cause and how long they
/// took, the places with most, and the worst.
fn summed(hitches: &VecDeque<serde_json::Value>) -> serde_json::Value {
    let ms = |row: &serde_json::Value| row["frame_ms"].as_f64().unwrap_or(0.0);
    let mut causes: BTreeMap<String, (usize, f64)> = BTreeMap::new();
    let mut places: BTreeMap<(i64, i64), (usize, f64)> = BTreeMap::new();
    for row in hitches {
        let cause = causes
            .entry(row["cause"].as_str().unwrap_or("?").to_string())
            .or_default();
        cause.0 += 1;
        cause.1 += ms(row);
        let at = |n: usize| row["at"][n].as_f64().unwrap_or(0.0);
        let place = places
            .entry((
                (at(0) / PLACE as f64).floor() as i64,
                (at(2) / PLACE as f64).floor() as i64,
            ))
            .or_default();
        place.0 += 1;
        place.1 += ms(row);
    }
    let mut places: Vec<_> = places.into_iter().collect();
    places.sort_by(|a, b| b.1.1.total_cmp(&a.1.1));
    let mut worst: Vec<&serde_json::Value> = hitches.iter().collect();
    worst.sort_by(|a, b| ms(b).total_cmp(&ms(a)));
    json!({
        "hitches": hitches.len(),
        "by_cause": causes
            .into_iter()
            .map(|(cause, (count, ms))| json!({"cause": cause, "count": count, "ms": ms.round()}))
            .collect::<Vec<_>>(),
        "by_place": places
            .into_iter()
            .take(10)
            .map(|((x, z), (count, ms))| json!({
                "x": x as f32 * PLACE,
                "z": z as f32 * PLACE,
                "count": count,
                "ms": ms.round(),
            }))
            .collect::<Vec<_>>(),
        "worst": worst
            .into_iter()
            .take(15)
            .map(|row| {
                let mut row = row.clone();
                if let Some(row) = row.as_object_mut() {
                    row.remove("systems");
                }
                row
            })
            .collect::<Vec<_>>(),
    })
}

/// The value `share` of the way up `values`, sorted: a half is the median.
fn ranked(values: impl IntoIterator<Item = f32>, share: f32) -> f32 {
    let mut sorted: Vec<f32> = values.into_iter().collect();
    if sorted.is_empty() {
        return 0.0;
    }
    sorted.sort_by(f32::total_cmp);
    sorted[((sorted.len() - 1) as f32 * share).round() as usize]
}

/// What a sweep draws the world without.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Clouds,
    Sea,
    Ground,
    People,
    /// The city's fill lights, the level's own lights, and its pieces.
    Fills,
    Lamps,
    City,
    Shadows,
}

impl Part {
    const ALL: [Part; 8] = [
        Part::Clouds,
        Part::Sea,
        Part::Ground,
        Part::People,
        Part::Fills,
        Part::Lamps,
        Part::City,
        Part::Shadows,
    ];

    fn name(self) -> &'static str {
        match self {
            Part::Clouds => "clouds",
            Part::Sea => "sea",
            Part::Ground => "ground",
            Part::People => "people_drawn",
            Part::Fills => "city_fill_lights",
            Part::Lamps => "level_lights",
            Part::City => "city_drawn",
            Part::Shadows => "shadows",
        }
    }
}

#[derive(Resource, Default)]
struct Sweep {
    /// Which timing it is on: the whole world first and last, each part
    /// between. None while idle.
    step: Option<usize>,
    since: f32,
    timed: Vec<f32>,
    /// The median of each step's frames so far.
    medians: Vec<f32>,
    hidden: Vec<(Entity, Visibility)>,
    found: Option<serde_json::Value>,
}

impl Sweep {
    fn part(step: usize) -> Option<Part> {
        step.checked_sub(1).and_then(|i| Part::ALL.get(i).copied())
    }
}

/// To a hundredth, and as the wider number JSON prints without a tail.
fn hundredths(v: f32) -> f64 {
    (v as f64 * 100.0).round() / 100.0
}

/// What a part saved of `whole` when the frame took `without`.
fn saved(whole: f32, without: f32) -> f64 {
    hundredths(whole - without)
}

type Drawn = (
    Entity,
    &'static mut Visibility,
    Has<MeshMaterial3d<Sky>>,
    Has<MeshMaterial3d<Water>>,
    Has<MeshMaterial3d<Ground>>,
    Has<Figure>,
    Has<crate::places::city::Fill>,
    Has<bevy::light::RectLight>,
    Has<crate::places::scene::pieces::Placed>,
);

type Of = Or<(
    With<MeshMaterial3d<Sky>>,
    With<MeshMaterial3d<Water>>,
    With<MeshMaterial3d<Ground>>,
    With<Figure>,
    With<crate::places::city::Fill>,
    With<bevy::light::RectLight>,
    With<crate::places::scene::pieces::Placed>,
)>;

fn sweep(
    time: Res<Time<Real>>,
    shared: Res<Shared>,
    mut sweep: ResMut<Sweep>,
    mut shadowless: ResMut<Shadowless>,
    mut drawn: Query<Drawn, Of>,
) {
    let Some(step) = sweep.step else {
        let mut served = shared.0.lock().unwrap();
        if std::mem::take(&mut served.sweep_asked) {
            *sweep = Sweep {
                step: Some(0),
                ..default()
            };
        }
        return;
    };
    sweep.since += time.delta_secs();
    if sweep.since < SETTLE {
        return;
    }
    sweep.timed.push(time.delta_secs() * 1000.0);
    if sweep.since < SETTLE + TIMED {
        return;
    }
    let median = ranked(std::mem::take(&mut sweep.timed), 0.5);
    sweep.medians.push(median);
    for (entity, visibility) in std::mem::take(&mut sweep.hidden) {
        if let Ok((_, mut now, ..)) = drawn.get_mut(entity) {
            *now = visibility;
        }
    }
    shadowless.0 = false;
    sweep.since = 0.0;
    let next = step + 1;
    match Sweep::part(next) {
        Some(Part::Shadows) => shadowless.0 = true,
        Some(part) => {
            for (entity, mut visibility, clouds, sea, ground, person, fill, lamp, piece) in
                &mut drawn
            {
                let of_it = match part {
                    Part::Clouds => clouds,
                    Part::Sea => sea,
                    Part::Ground => ground,
                    Part::People => person,
                    Part::Fills => fill,
                    Part::Lamps => lamp,
                    Part::City => piece,
                    Part::Shadows => false,
                };
                if of_it {
                    sweep.hidden.push((entity, *visibility));
                    *visibility = Visibility::Hidden;
                }
            }
        }
        None if next == Part::ALL.len() + 1 => {}
        None => {
            let whole = (sweep.medians[0] + median) / 2.0;
            let saves: serde_json::Map<String, serde_json::Value> = Part::ALL
                .iter()
                .zip(&sweep.medians[1..])
                .map(|(part, without)| (part.name().to_owned(), json!(saved(whole, *without))))
                .collect();
            sweep.found = Some(json!({
                "whole_ms": saved(whole, 0.0),
                "whole_before_and_after_ms": [saved(sweep.medians[0], 0.0), saved(median, 0.0)],
                "saved_without_ms": saves,
                "at_the_displays_pace": at_a_displays_pace(whole),
            }));
            info!("costs: {}", sweep.found.as_ref().unwrap());
            sweep.step = None;
            return;
        }
    }
    sweep.step = Some(next);
}

/// Whether a frame of `ms` is one a display of sixty or a hundred and twenty
/// a second paces, when nothing drawn under that shows in its time.
fn at_a_displays_pace(ms: f32) -> bool {
    [1000.0 / 60.0, 1000.0 / 120.0]
        .iter()
        .any(|pace: &f32| (ms - pace).abs() < pace * 0.04)
}

#[allow(clippy::too_many_arguments)]
fn report(
    time: Res<Time<Real>>,
    shared: Res<Shared>,
    frames: Res<Frames>,
    sweep: Res<Sweep>,
    day: Res<Day>,
    window: Query<&Window, With<PrimaryWindow>>,
    player: Query<&Transform, With<Followed>>,
    mut since: Local<f32>,
) {
    *since += time.delta_secs();
    if *since < REPORT_EVERY {
        return;
    }
    *since = 0.0;
    let round = hundredths;
    let whole = |share: f32| round(ranked(frames.whole.iter().copied(), share));
    let median = ranked(frames.whole.iter().copied(), 0.5);
    let report = json!({
        "frame_ms": {"median": round(median), "p90": whole(0.9), "worst": whole(1.0)},
        "fps": round(1000.0 / median.max(0.001)),
        "main_world_ms": round(ranked(frames.main.iter().copied(), 0.5)),
        "at_the_displays_pace": at_a_displays_pace(median),
        "window": window.single().ok().map(|w| [w.physical_width(), w.physical_height()]),
        "hour": round(day.hour),
        "at": player.single().ok().map(|at| at.translation.to_array().map(round)),
        "sweep": match sweep.step {
            Some(step) => json!({"timing": Sweep::part(step).map_or("whole", Part::name)}),
            None => sweep.found.clone().unwrap_or(json!("none yet; ask /sweep")),
        },
    });
    shared.0.lock().unwrap().report = report.to_string();
}

#[derive(Resource, Default)]
struct Log {
    file: Option<File>,
    since: f32,
    /// Seconds logged, and those of them a sweep was not blinking through.
    seconds: u32,
    /// By what was timed: the sum of its seconds, how many, and its worst.
    timed: BTreeMap<String, (f64, u32, f64)>,
}

impl Log {
    fn count(&mut self, name: &str, ms: f64) {
        let (sum, seconds, worst) = self.timed.entry(name.to_owned()).or_default();
        *sum += ms;
        *seconds += 1;
        *worst = worst.max(ms);
    }

    /// Each thing timed, its mean and its worst second, the dearest first.
    fn profile(&self) -> serde_json::Value {
        let mut rows: Vec<(&String, f64, f64)> = self
            .timed
            .iter()
            .map(|(name, (sum, seconds, worst))| (name, sum / f64::from((*seconds).max(1)), *worst))
            .collect();
        rows.sort_by(|a, b| b.1.total_cmp(&a.1));
        json!({
            "seconds": self.seconds,
            "mean_and_worst_ms": rows
                .into_iter()
                .map(|(name, mean, worst)| json!([name, hundredths(mean as f32), hundredths(worst as f32)]))
                .collect::<Vec<_>>(),
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn log(
    time: Res<Time<Real>>,
    shared: Res<Shared>,
    frames: Res<Frames>,
    sweep: Res<Sweep>,
    day: Res<Day>,
    orbit: Res<Orbit>,
    diagnostics: Res<DiagnosticsStore>,
    player: Query<&Transform, With<Followed>>,
    ground: Option<Res<crate::world::terrain::Load>>,
    screen: Option<Res<State<crate::base::Screen>>>,
    mut log: ResMut<Log>,
) {
    log.since += time.delta_secs();
    if log.since < LOG_EVERY {
        return;
    }
    log.since = 0.0;
    // The last second's frames, of those kept.
    let mut left = LOG_EVERY * 1000.0;
    let last: Vec<(f32, f32)> = frames
        .whole
        .iter()
        .zip(&frames.main)
        .rev()
        .take_while(|(whole, _)| {
            left -= **whole;
            left > -**whole
        })
        .map(|(whole, main)| (*whole, *main))
        .collect();
    let whole = |share: f32| ranked(last.iter().map(|f| f.0), share);
    let main = ranked(last.iter().map(|f| f.1), 0.5);
    let passes: BTreeMap<String, f64> = diagnostics
        .iter()
        .filter_map(|d| {
            let path = d.path().as_str();
            let name = path.strip_prefix("render/")?;
            let (name, kind) = name.rsplit_once('/')?;
            let kind = match kind {
                "elapsed_gpu" => "gpu",
                "elapsed_cpu" => "cpu",
                _ => return None,
            };
            Some((format!("{kind} {name}"), d.smoothed()?))
        })
        .collect();
    // Each system's time a frame, of those that took a hundredth of a
    // millisecond or more.
    let systems: BTreeMap<String, f64> = std::mem::take(&mut *SYSTEMS.lock().unwrap())
        .into_iter()
        .map(|(name, ms)| (name, ms / last.len().max(1) as f64))
        .filter(|(_, ms)| *ms >= 0.01)
        .collect();
    let sweeping = sweep.step.is_some();
    if !sweeping {
        for (name, ms) in &systems {
            log.count(&format!("sys {name}"), *ms);
        }
        log.seconds += 1;
        log.count("frame", f64::from(whole(0.5)));
        log.count("main world", f64::from(main));
        for (name, ms) in &passes {
            log.count(name, *ms);
        }
    }
    let line = json!({
        "t": hundredths(time.elapsed_secs()),
        "frame_ms": [hundredths(whole(0.5)), hundredths(whole(0.9)), hundredths(whole(1.0))],
        "frames": last.len(),
        "main_world_ms": hundredths(main),
        "at": player.single().ok().map(|at| at.translation.to_array().map(hundredths)),
        "yaw": hundredths(orbit.yaw),
        "pitch": hundredths(orbit.pitch),
        "distance": hundredths(orbit.distance),
        "hour": hundredths(day.hour),
        "sweeping": sweeping,
        "screen": screen.map(|screen| format!("{:?}", screen.get())),
        "ground": ground.map(|ground| *ground),
        "systems": systems.iter().map(|(name, ms)| (name.clone(), json!(hundredths(*ms as f32)))).collect::<serde_json::Map<_, _>>(),
        "passes": passes.iter().map(|(name, ms)| (name.clone(), json!(hundredths(*ms as f32)))).collect::<serde_json::Map<_, _>>(),
    })
    .to_string();
    if let Some(file) = &mut log.file {
        let _ = writeln!(file, "{line}");
    }
    let mut served = shared.0.lock().unwrap();
    served.log.push_back(line);
    if served.log.len() > LOG_KEPT {
        served.log.pop_front();
    }
    served.profile = log.profile().to_string();
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// The port served to a test, with a folder of its own.
    pub struct Port {
        pub at: std::net::SocketAddr,
        pub folder: PathBuf,
        token: String,
        shared: Shared,
    }

    impl Port {
        pub fn open(name: &str) -> Self {
            let folder =
                std::env::temp_dir().join(format!("rentearth-port-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            let (listener, door, folder) = open(0, &folder.join("costs.jsonl")).unwrap();
            let port = Self {
                at: listener.local_addr().unwrap(),
                folder: folder.clone(),
                token: door.token().to_owned(),
                shared: Shared::default(),
            };
            port.shared.0.lock().unwrap().report = "the report".into();
            let shared = port.shared.clone();
            std::thread::spawn(move || serve(listener, door, folder, shared));
            port
        }

        /// The whole answer to these bytes.
        pub fn sent(&self, bytes: &str) -> String {
            use std::io::Read;
            let mut stream = std::net::TcpStream::connect(self.at).unwrap();
            stream.write_all(bytes.as_bytes()).unwrap();
            let mut said = String::new();
            stream.read_to_string(&mut said).unwrap();
            assert!(!said.to_lowercase().contains("access-control"), "{said}");
            said
        }

        /// The status and body, asked as the runner asks.
        pub fn asked(&self, line: &str) -> (String, String) {
            let key = format!("X-Rentearth-Token: {}\r\n", self.token);
            self.asked_with(line, &format!("Host: {}\r\n{key}", self.at))
        }

        pub fn asked_with(&self, line: &str, headers: &str) -> (String, String) {
            let said = self.sent(&format!("{line} HTTP/1.1\r\n{headers}\r\n"));
            let (head, body) = said.split_once("\r\n\r\n").unwrap();
            let status = head.split(' ').nth(1).unwrap();
            (status.to_owned(), body.to_owned())
        }

        /// Headers a web page can have a browser send, each short of one thing
        /// or with one too many.
        pub fn forged(&self) -> [String; 4] {
            let (at, port, token) = (self.at, self.at.port(), &self.token);
            [
                format!("Host: {at}\r\n"),
                format!("Host: {at}\r\nX-Rentearth-Token: {}\r\n", "0".repeat(64)),
                format!("Host: evil.example:{port}\r\nX-Rentearth-Token: {token}\r\n"),
                format!(
                    "Host: {at}\r\nOrigin: http://evil.example\r\nX-Rentearth-Token: {token}\r\n"
                ),
            ]
        }
    }

    impl Drop for Port {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    #[test]
    fn the_costs_are_served_to_this_machine_alone() {
        let port = Port::open("alone");
        assert!(port.at.ip().is_loopback());
        assert_eq!(port.asked("GET /"), ("200".into(), "the report".into()));
    }

    #[test]
    fn a_web_page_neither_reads_the_costs_nor_starts_a_sweep() {
        let port = Port::open("forged");
        for headers in port.forged() {
            for line in ["GET /", "GET /log", "POST /sweep", "OPTIONS /sweep"] {
                let (status, body) = port.asked_with(line, &headers);
                assert_eq!(status, "403", "{line} {headers}");
                assert!(!body.contains("the report"));
            }
        }
        assert_eq!(port.asked("GET /sweep").0, "405");
        assert_eq!(port.asked("OPTIONS /sweep").0, "405");
        assert!(!port.shared.0.lock().unwrap().sweep_asked);
        assert_eq!(port.asked("POST /sweep").0, "200");
        assert!(port.shared.0.lock().unwrap().sweep_asked);
    }

    #[test]
    fn a_request_without_end_is_let_go_and_the_next_answered() {
        let port = Port::open("endless");
        let mut long = std::net::TcpStream::connect(port.at).unwrap();
        let _ = long.write_all(&[b'a'; 64 * 1024]);
        let mut slow = std::net::TcpStream::connect(port.at).unwrap();
        slow.write_all(b"GET / HTTP/1.1\r\n").unwrap();
        assert_eq!(port.asked("GET /").0, "200");
    }

    /// The build that ships plays nothing.
    #[cfg(not(feature = "drive"))]
    #[test]
    fn without_the_drive_nothing_is_played_from_the_port() {
        let port = Port::open("shipped");
        for line in ["POST /press?key=KeyW", "POST /move?x=9", "GET /state"] {
            assert_eq!(port.asked(line).0, "404", "{line}");
        }
    }

    #[test]
    fn hitches_are_summed_by_cause_and_by_place_worst_first() {
        let row = |cause: &str, ms: f64, x: f64| json!({"cause": cause, "frame_ms": ms, "at": [x, 0.0, 5.0], "systems": []});
        let hitches = VecDeque::from([
            row("compile", 600.0, 3.0),
            row("main", 30.0, 3.0),
            row("compile", 160.0, 45.0),
        ]);
        let sum = summed(&hitches);
        assert_eq!(sum["hitches"], 3);
        assert_eq!(
            sum["by_cause"][0],
            json!({"cause": "compile", "count": 2, "ms": 760.0})
        );
        assert_eq!(
            sum["by_place"][0],
            json!({"x": 0.0, "z": 0.0, "count": 2, "ms": 630.0})
        );
        assert_eq!(sum["worst"][0]["frame_ms"], 600.0);
        assert!(sum["worst"][0].get("systems").is_none());
    }

    #[test]
    fn a_profile_is_the_mean_and_the_worst_of_each_thing_timed_dearest_first() {
        let mut log = Log {
            seconds: 2,
            ..default()
        };
        log.count("sea", 4.0);
        log.count("sea", 8.0);
        log.count("frame", 30.0);
        assert_eq!(
            log.profile(),
            json!({"seconds": 2, "mean_and_worst_ms": [["frame", 30.0, 30.0], ["sea", 6.0, 8.0]]})
        );
    }

    #[test]
    fn a_sweep_times_the_whole_then_each_part_then_the_whole() {
        assert_eq!(Sweep::part(0), None);
        assert_eq!(Sweep::part(1), Some(Part::Clouds));
        assert_eq!(Sweep::part(Part::ALL.len()), Some(Part::Shadows));
        assert_eq!(Sweep::part(Part::ALL.len() + 1), None);
    }

    #[test]
    fn the_median_is_ranked_and_a_displays_pace_is_known() {
        assert_eq!(ranked([5.0, 1.0, 3.0], 0.5), 3.0);
        assert_eq!(ranked([5.0, 1.0, 3.0], 1.0), 5.0);
        assert_eq!(ranked([], 0.5), 0.0);
        assert!(at_a_displays_pace(8.4) && at_a_displays_pace(16.6));
        assert!(!at_a_displays_pace(24.0));
        assert_eq!(saved(20.0, 14.5), 5.5);
    }
}
