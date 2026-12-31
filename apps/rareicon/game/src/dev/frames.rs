//! Every frame's cost, handed to the page for a harness to read.
//!
//! `hitch` already says how a thirty-second window went and `ui::readout` says
//! how the last two seconds went, and both are the right tool for a person
//! watching. Neither is a thing another program can read, and neither survives
//! the session: the question "is this build holding sixteen milliseconds, and
//! which set stopped it" is asked about a build nobody is sat in front of.
//!
//! So this writes one row per frame onto the window -- the frame's own cost and
//! each [`GameSet`](crate::GameSet)'s share of it -- and leaves the arithmetic
//! to whoever reads it. A mean is the wrong shape for this: the frames a player
//! feels are the worst one in sixty, and an average over a second is exactly
//! the operation that hides them.
//!
//! Off unless the page asks, with `?frames=1`. Compiled into the shipped module
//! for the same reason `net::probe` is: a harness has to measure the artifact a
//! player gets.

use bevy::prelude::*;

use super::spend::LastFrame;

/// Rows kept on the page. A minute at sixty frames, and the harness reads the
/// array when it is done rather than while it fills.
#[cfg(target_arch = "wasm32")]
const TRACE: u32 = 3_600;

/// Whether the frame trace was asked for.
///
/// Public because `spend` takes the marks this reports, and so has to know
/// whether anybody wants them before it decides to cost a frame anything.
pub fn wanted() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        super::asked("frames").is_some_and(|value| value != "0")
    }
    // Natively there is no page to write to, and the log line `spend` already
    // prints is the better answer at a terminal.
    #[cfg(not(target_arch = "wasm32"))]
    {
        false
    }
}

pub struct FramesPlugin;

impl Plugin for FramesPlugin {
    fn build(&self, app: &mut App) {
        if !wanted() {
            return;
        }
        // `Last`, so the row is a whole frame, and after `spend::tally` wrote
        // the spans this reports -- that runs in `Update`, which is over.
        app.add_systems(Last, publish);
    }
}

fn publish(spans: Option<Res<LastFrame>>, time: Res<Time<Real>>) {
    let Some(spans) = spans else {
        return;
    };
    // `Time<Real>`, for the reason `hitch` gives: the virtual clock clamps its
    // delta at a quarter second, so every freeze worth finding reads as 250ms.
    write(time.delta_secs() * 1000.0, &spans);
}

/// Appends to `window.rareiconFrames`.
///
/// A row is a flat array of numbers and not an object: this runs sixty times a
/// second inside the thing it is measuring, and a fresh object per frame with a
/// key per set is allocation the measurement would then be reporting as the
/// game's.
#[cfg(target_arch = "wasm32")]
fn write(frame: f32, spans: &LastFrame) {
    use wasm_bindgen::{JsCast, JsValue};

    use super::spend::SETS;

    let window = crate::page::global();

    // Work pushed, popped and finished rather than a count of workers: a pool
    // may report fifteen and finish nothing.
    let (pushed, popped, finished) = pool();
    let row = js_sys::Array::new_with_length(4 + SETS.len() as u32);
    row.set(0, JsValue::from_f64(f64::from(frame)));
    for (at, span) in spans.sets.iter().enumerate() {
        row.set(1 + at as u32, JsValue::from_f64(f64::from(*span)));
    }
    let after = 1 + SETS.len() as u32;
    row.set(after, JsValue::from_f64(pushed as f64));
    row.set(after + 1, JsValue::from_f64(popped as f64));
    row.set(after + 2, JsValue::from_f64(finished as f64));

    let key = JsValue::from_str("rareiconFrames");
    let trace: js_sys::Array = match js_sys::Reflect::get(&window, &key) {
        Ok(existing) if existing.is_instance_of::<js_sys::Array>() => existing.unchecked_into(),
        _ => {
            let fresh = js_sys::Array::new();
            let _ = js_sys::Reflect::set(&window, &key, &fresh);
            // The column names, beside the rows, so a reader needs no copy of
            // `SETS` in another language to know what it is holding.
            let names = js_sys::Array::new();
            names.push(&JsValue::from_str("frame"));
            for (_, name) in SETS.iter() {
                names.push(&JsValue::from_str(name));
            }
            for name in ["pushed", "popped", "finished"] {
                names.push(&JsValue::from_str(name));
            }
            let _ = js_sys::Reflect::set(&window, &JsValue::from_str("rareiconFrameNames"), &names);
            crate::page::mirror("rareiconFrameNames", &names, false, 0);
            fresh
        }
    };
    trace.push(&row);
    while trace.length() > TRACE {
        trace.shift();
    }
    crate::page::mirror("rareiconFrames", &row, true, TRACE);
}

#[cfg(not(target_arch = "wasm32"))]
fn write(_frame: f32, _spans: &LastFrame) {}

/// What the worker pool has pushed, popped and finished, or zeroes on a build
/// that has no pool to ask.
#[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
fn pool() -> (usize, usize, usize) {
    bevy_tasker::counters()
}

#[cfg(all(target_arch = "wasm32", not(target_feature = "atomics")))]
fn pool() -> (usize, usize, usize) {
    (0, 0, 0)
}
