//! The one session, shared with the service: it hears fixes and frames while Godot is paused.

use std::{
    path::Path,
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicI64, Ordering},
    },
    time::Duration,
};

use geoatlas_core::{
    geo::Geo,
    note::clock,
    offer::{Offer, Terms},
    session::{Fix, Session},
};
use godot::{classes::Time, prelude::*};

static SESSION: Mutex<Option<Session>> = Mutex::new(None);
static REVISION: AtomicI64 = AtomicI64::new(0);

fn lock() -> MutexGuard<'static, Option<Session>> {
    SESSION.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Every change goes through here, so that the screen knows to look again.
pub fn change<T>(f: impl FnOnce(&mut Session) -> T) -> Option<T> {
    let mut held = lock();
    REVISION.fetch_add(1, Ordering::Relaxed);
    held.as_mut().map(f)
}

/// Whichever of Godot and the service comes first opens it.
pub fn open(dir: &Path) -> std::io::Result<()> {
    let mut held = lock();
    if held.is_none() {
        *held = Some(Session::open(dir)?);
        REVISION.fetch_add(1, Ordering::Relaxed);
    }
    Ok(())
}

pub fn fix(lat: f64, lon: f64, accuracy_m: f64, ms: i64) {
    change(|s| {
        s.moved(Fix {
            at: Geo { lat, lon },
            accuracy_m,
            ms,
        })
    });
}

/// Where the app may end: waits, but not for long, until all is on the disk.
pub fn flush() {
    let saved = lock().as_ref().map(Session::flush);
    if let Some(saved) = saved {
        let _ = saved.recv_timeout(Duration::from_secs(2));
    }
}

fn zone_min() -> i32 {
    let zone = Time::singleton().get_time_zone_from_system();
    zone.get("bias")
        .and_then(|b| b.try_to::<i64>().ok())
        .unwrap_or(0) as i32
}

fn now() -> i64 {
    (Time::singleton().get_unix_time_from_system() * 1000.0) as i64
}

#[derive(GodotClass)]
#[class(init, base = RefCounted)]
struct ShiftBook {}

#[godot_api]
impl ShiftBook {
    /// Empty when open, else why not.
    #[func]
    fn open(&self, dir: GString) -> GString {
        match open(Path::new(&dir.to_string())) {
            Ok(()) => GString::new(),
            Err(e) => (&e.to_string()).into(),
        }
    }

    /// Differs once anything changed, in the service too.
    #[func]
    fn revision(&self) -> i64 {
        REVISION.load(Ordering::Relaxed) + lock().as_ref().map_or(0, Session::changed)
    }

    /// `Snapshot` as JSON; empty before `open`.
    #[func]
    fn snapshot(&self) -> GString {
        lock()
            .as_ref()
            .map(|s| serde_json::to_string(&s.snapshot()).unwrap_or_default())
            .map_or_else(GString::new, |t| (&t).into())
    }

    /// `History` of the last seven days as JSON; empty before `open`.
    #[func]
    fn history(&self, most: i64) -> GString {
        let week_ms = now() - 7 * 24 * 3600 * 1000;
        lock()
            .as_ref()
            .map(|s| serde_json::to_string(&s.history(most as usize, week_ms)).unwrap_or_default())
            .map_or_else(GString::new, |t| (&t).into())
    }

    #[func]
    fn start(&self) {
        change(|s| s.start(now()));
    }

    #[func]
    fn stop(&self) {
        change(|s| s.stop(now()));
    }

    #[func]
    fn moved(&self, lat: f64, lon: f64, accuracy_m: f64) {
        fix(lat, lon, accuracy_m, now());
    }

    #[func]
    fn screen(&self, lines: PackedStringArray) {
        let lines: Vec<String> = lines.as_slice().iter().map(|l| l.to_string()).collect();
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        change(|s| {
            s.zone_min = zone_min();
            s.screen(&lines, now())
        });
    }

    #[func]
    fn take_shown(&self) {
        change(|s| s.take_shown(now()));
    }

    #[func]
    fn dismiss(&self) {
        change(Session::dismiss);
    }

    #[func]
    fn take(&self, pay: f64, miles: f64, minutes: i64, pickup: GString, dropoff: GString) {
        let offer = Offer {
            pay_cents: (pay * 100.0).round().clamp(0.0, 1e7) as u32,
            miles: miles.clamp(0.0, 1e4),
            minutes: minutes.clamp(0, 10_000) as u32,
            pickup: pickup.to_string(),
            dropoff: dropoff.to_string(),
        };
        change(|s| s.take(offer, now()));
    }

    #[func]
    fn advance(&self, id: i64) {
        change(|s| s.advance(id as u64, now()));
    }

    #[func]
    fn cancel(&self, id: i64) {
        change(|s| s.cancel(id as u64, now()));
    }

    #[func]
    fn set_terms(&self, cost_per_mile: f64, want_per_mile: f64, want_per_hour: f64) {
        change(|s| {
            s.set_terms(Terms {
                cost_per_mile,
                want_per_mile,
                want_per_hour,
            })
        });
    }

    /// `Notebook` as JSON; empty before `open`.
    #[func]
    fn notes(&self) -> GString {
        lock()
            .as_ref()
            .map(|s| serde_json::to_string(&s.notebook()).unwrap_or_default())
            .map_or_else(GString::new, |t| (&t).into())
    }

    /// Empty when saved, else what is missing. Note 0 is a new one.
    #[func]
    fn save_note(
        &self,
        id: i64,
        place: GString,
        words: GString,
        stops: GString,
        only_here: bool,
    ) -> GString {
        let [place, words, stops] = [place, words, stops].map(|t| t.to_string());
        let what = [place.as_str(), words.as_str(), stops.as_str()];
        match change(|s| s.save_note(id as u64, what, only_here, now())) {
            Some(Ok(())) => GString::new(),
            Some(Err(why)) => why.into(),
            None => "Your notes could not be opened.".into(),
        }
    }

    #[func]
    fn remove_note(&self, id: i64) {
        change(|s| s.remove_note(id as u64));
    }

    /// `stops` of a note as the driver reads it.
    #[func]
    fn clock(&self, minute: i64) -> GString {
        (&clock(minute.clamp(0, 1439) as u16)).into()
    }

    #[func]
    fn flush(&self) {
        flush();
    }

    #[func]
    fn set_name(&self, name: GString) {
        change(|s| s.set_name(&name.to_string()));
    }

    /// Empty when saved, else what is missing. Car 0 is a new one.
    #[func]
    fn save_car(&self, id: i64, name: GString, cost_per_mile: f64) -> GString {
        match change(|s| s.save_car(id as u64, &name.to_string(), cost_per_mile)) {
            Some(Ok(())) => GString::new(),
            Some(Err(why)) => why.into(),
            None => "Your cars could not be opened.".into(),
        }
    }

    #[func]
    fn use_car(&self, id: i64) {
        change(|s| s.use_car(id as u64));
    }

    #[func]
    fn remove_car(&self, id: i64) {
        change(|s| s.remove_car(id as u64));
    }
}
