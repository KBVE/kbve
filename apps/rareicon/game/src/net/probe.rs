//! What the page may read about the link, for the harness in `web/e2e`.
//!
//! The measurement this exists for is the slide a player sees after letting go
//! of a key, and that number cannot be had from outside: a screenshot has no
//! coordinates and the tick a release landed on is not a wall-clock instant.
//! So the client says where it drew the body, what the server says, and the
//! three numbers that decide between the two reasons the two can differ --
//! input delay, which stops a body late by design, and a rollback, which drags
//! it forward after the fact.
//!
//! Off unless the page asks. It is compiled into the shipped module because
//! `wasm.sh` builds one pair of variants and the harness has to drive the same
//! artifact a player gets; a build that only the test has is a build the test
//! proves nothing about.

use bevy::prelude::*;
use lightyear::input::native::prelude::InputMarker;
use lightyear::prelude::{
    LocalTimeline, LocalTimelineSync, PingManager, PredictionManager, PredictionMetrics,
    VisualCorrection,
};
use mmorpg_net::dim2::{PlayerInput, Position, Velocity as Sent};

/// Samples kept on the page. A minute of ticks, which is longer than any press
/// the harness holds.
#[cfg(target_arch = "wasm32")]
const TRACE: u32 = 1_800;

#[cfg(target_arch = "wasm32")]
const PROBE_META: &str = "rareicon:probe";

pub struct ProbePlugin;

impl Plugin for ProbePlugin {
    fn build(&self, app: &mut App) {
        if !wanted() {
            return;
        }
        // One row per tick, not per frame. The harness runs the browser on a
        // software renderer, where the frame rate is whatever it turns out to
        // be -- and a trace sampled at that rate measures a distance to within
        // however far a body travels between two frames. The simulation runs at
        // thirty ticks a second whatever the renderer manages.
        app.add_systems(FixedPostUpdate, sample.run_if(not(resimulating)));
    }
}

/// Only a page that carries the tag, and only in a browser: the harness drives
/// the browser build, and a native run has no page to write to.
#[cfg(target_arch = "wasm32")]
fn wanted() -> bool {
    crate::page::tagged(PROBE_META)
}

#[cfg(not(target_arch = "wasm32"))]
fn wanted() -> bool {
    false
}

/// A rollback runs the fixed schedules again over the ticks it is replaying,
/// and those passes are not samples: they would put several rows on one tick
/// and leave the trace saying the body was in two places.
fn resimulating(prediction: Res<PredictionManager>) -> bool {
    prediction.is_rollback()
}

/// The body this client steers, as both ends see it.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
struct Sample {
    tick: u32,
    /// Milliseconds on the page's own clock, which is what the harness stamps
    /// its key events with.
    at: f64,
    /// Where the last frame was drawn, correction and all. A tick behind the
    /// renderer rather than the other way round, which is the price of a trace
    /// that does not thin out when the renderer does.
    drawn: Vec2,
    /// Where the simulation says it is, which a correction is still easing
    /// away from.
    sim: Vec2,
    velocity: Vec2,
    /// How far the last correction still has to travel.
    correction: f32,
    rtt_ms: f64,
    jitter_ms: f64,
    /// Ticks this client's own input is held back by before it is simulated,
    /// which is how long a release takes to stop the body even on a perfect
    /// link.
    delay: u16,
    synced: bool,
    rollbacks: u32,
    rollback_ticks: u32,
}

fn sample(
    timeline: Res<LocalTimeline>,
    sync: Res<LocalTimelineSync>,
    metrics: Res<PredictionMetrics>,
    link: Query<&PingManager>,
    body: Query<
        (
            &GlobalTransform,
            &Position,
            &Sent,
            Option<&VisualCorrection<Position>>,
        ),
        With<InputMarker<PlayerInput>>,
    >,
) {
    let Ok((drawn, position, velocity, correction)) = body.single() else {
        return;
    };
    let link = link.iter().next();

    write(&Sample {
        tick: timeline.tick().0,
        at: now(),
        drawn: drawn.translation().truncate(),
        sim: position.0,
        velocity: velocity.0,
        correction: correction.map_or(0.0, |correction| correction.error.0.length()),
        rtt_ms: link.map_or(0.0, |link| link.rtt().as_secs_f64() * 1_000.0),
        jitter_ms: link.map_or(0.0, |link| link.jitter().as_secs_f64() * 1_000.0),
        delay: sync.input_delay(),
        synced: sync.is_synced(),
        rollbacks: metrics.rollbacks,
        rollback_ticks: metrics.rollback_ticks,
    });
}

#[cfg(target_arch = "wasm32")]
fn now() -> f64 {
    js_sys::Date::now()
}

#[cfg(not(target_arch = "wasm32"))]
fn now() -> f64 {
    0.0
}

/// Appends to `window.rareiconTrace` and leaves the newest sample in
/// `window.rareiconProbe`.
///
/// Through `Reflect` rather than a typed binding, for the same reason
/// `world::ready` tells the page that way: it needs no further web-sys feature
/// and cannot fail the build on a browser missing the object. The array is
/// read back off the window each frame rather than held here, because a
/// `JsValue` is not `Send` and a resource must be.
#[cfg(target_arch = "wasm32")]
fn write(sample: &Sample) {
    use wasm_bindgen::{JsCast, JsValue};

    let window = crate::page::global();

    let object = js_sys::Object::new();
    let field = |name: &str, value: JsValue| {
        let _ = js_sys::Reflect::set(&object, &JsValue::from_str(name), &value);
    };
    field("tick", JsValue::from_f64(f64::from(sample.tick)));
    field("at", JsValue::from_f64(sample.at));
    field("x", JsValue::from_f64(f64::from(sample.drawn.x)));
    field("y", JsValue::from_f64(f64::from(sample.drawn.y)));
    field("simX", JsValue::from_f64(f64::from(sample.sim.x)));
    field("simY", JsValue::from_f64(f64::from(sample.sim.y)));
    field("vx", JsValue::from_f64(f64::from(sample.velocity.x)));
    field("vy", JsValue::from_f64(f64::from(sample.velocity.y)));
    field(
        "correction",
        JsValue::from_f64(f64::from(sample.correction)),
    );
    field("rtt", JsValue::from_f64(sample.rtt_ms));
    field("jitter", JsValue::from_f64(sample.jitter_ms));
    field("delay", JsValue::from_f64(f64::from(sample.delay)));
    field("synced", JsValue::from_bool(sample.synced));
    field("rollbacks", JsValue::from_f64(f64::from(sample.rollbacks)));
    field(
        "rollbackTicks",
        JsValue::from_f64(f64::from(sample.rollback_ticks)),
    );

    let key = JsValue::from_str("rareiconTrace");
    let trace: js_sys::Array = match js_sys::Reflect::get(&window, &key) {
        Ok(existing) if existing.is_instance_of::<js_sys::Array>() => existing.unchecked_into(),
        _ => {
            let fresh = js_sys::Array::new();
            let _ = js_sys::Reflect::set(&window, &key, &fresh);
            fresh
        }
    };
    trace.push(&object);
    // A run long enough to fill this is one the harness is no longer measuring
    // the start of, and an array that grows all session is a tab that runs out
    // of memory mid-test.
    while trace.length() > TRACE {
        trace.shift();
    }

    let _ = js_sys::Reflect::set(&window, &JsValue::from_str("rareiconProbe"), &object);
    crate::page::mirror("rareiconTrace", &object, true, TRACE);
    crate::page::mirror("rareiconProbe", &object, false, 0);
}

#[cfg(not(target_arch = "wasm32"))]
fn write(_sample: &Sample) {}
