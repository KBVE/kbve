//! Screenshot of the running game, off unless `RAREICON_SHOT` names a file.
//!
//! ```sh
//! RAREICON_SHOT=dist/tree/world.png cargo run
//! ```
//!
//! `RAREICON_SHOT_WINDOW` takes the window instead, with the interface on it.

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};

pub fn taking() -> bool {
    std::env::var_os("RAREICON_SHOT").is_some()
}

/// Seconds to wait first: chunks stream in and materials compile on first draw.
const SETTLE: f32 = 4.0;

/// Overridden by `RAREICON_SHOT_AT`.
pub fn settle() -> f32 {
    std::env::var("RAREICON_SHOT_AT")
        .ok()
        .and_then(|at| at.trim().parse().ok())
        .unwrap_or(SETTLE)
        .max(0.5)
}

/// `RAREICON_SHOT_HOUR=0.0` is midnight.
fn hour() -> Option<f32> {
    std::env::var("RAREICON_SHOT_HOUR")
        .ok()
        .and_then(|at| at.trim().parse().ok())
}

/// `RAREICON_SHOT_DAY`, for seasonal crowns the start day never shows.
fn day() -> Option<u32> {
    std::env::var("RAREICON_SHOT_DAY")
        .ok()
        .and_then(|at| at.trim().parse().ok())
}

/// The hour a shot pins the world to, if it asks for one: on the day the
/// world starts on unless it names another.
/// `RAREICON_SPAWN`, in world units: where a shot's body stands.
#[cfg(feature = "host")]
pub fn spawn() -> Option<Vec2> {
    let raw = crate::dev::asked("spawn")?;
    let (x, y) = raw.split_once(',')?;
    Some(Vec2::new(x.trim().parse().ok()?, y.trim().parse().ok()?))
}

#[cfg(feature = "host")]
pub fn held() -> Option<rareicon_world::WorldTime> {
    if hour().is_none() && day().is_none() {
        return None;
    }
    let start = rareicon_world::WorldTime::default();
    let day = day().unwrap_or_else(|| start.day());
    let hour = hour().unwrap_or_else(|| start.clock());
    Some(rareicon_world::WorldTime::on_day(day, hour))
}

/// Written to the clock rather than to its views.
///
/// `TimeOfDay` and `Calendar` are both rewritten off `world::clock::Clock`
/// every frame by `clock::tick`, so setting either of them here lasted until
/// the next one and the hour silently went back to whatever the world thought
/// it was. Pinned before `tick` runs, so the views it writes are this hour.
fn hold_the_hour(
    mut world: ResMut<crate::world::clock::Clock>,
    mut clock: ResMut<crate::world::daylight::TimeOfDay>,
) {
    let day = day().unwrap_or_else(|| world.0.day());
    let hour = hour().unwrap_or_else(|| world.0.clock());
    world.0 = rareicon_world::WorldTime::on_day(day, hour);
    // Or `tick` walks it on from the hour it was just given.
    clock.frozen = true;
}

/// And the in-process server's, which would otherwise go on sending its own
/// hour for `tick` to slew back to, and keep its villagers to it.
#[cfg(feature = "host")]
fn hold_the_hosts_hour(
    world: Res<crate::world::clock::Clock>,
    held: Option<ResMut<mmorpg_net::dim2::HeldHour>>,
    mut commands: Commands,
) {
    match held {
        Some(mut held) => held.0 = world.0,
        None => commands.insert_resource(mmorpg_net::dim2::HeldHour(world.0)),
    }
}

/// `RAREICON_SPAWN` for a hosted world, where the server puts the body rather
/// than `actor::player`: held there for the shot, since the body the session
/// spawns is not the first one with a player's id to appear. Read as
/// `actor::player` reads it, in world units.
#[cfg(feature = "host")]
fn put_the_hosts_body(
    mut bodies: Query<&mut mmorpg_net::dim2::Position, With<mmorpg_net::PlayerId>>,
) {
    let Some(at) = spawn() else {
        return;
    };
    for mut body in &mut bodies {
        body.set_if_neq(mmorpg_net::dim2::Position(at));
    }
}

/// `RAREICON_SHOT_SKY=rain`, or `clear`, `overcast`, `fog`, with a strength
/// after a colon if wanted (`rain:heavy`, `fog:light`): the weather a run is
/// under, whatever the forecast or the server says.
fn sky() -> Option<(
    rareicon_world::weather::Weather,
    Option<rareicon_world::weather::Strength>,
)> {
    use rareicon_world::weather::{Strength, Weather};
    let named = std::env::var("RAREICON_SHOT_SKY").ok()?;
    let (weather, strength) = match named.split_once(':') {
        Some((weather, strength)) => (weather, Some(strength)),
        None => (named.as_str(), None),
    };
    let named_as = |one: &dyn std::fmt::Debug, name: &str| {
        format!("{one:?}").eq_ignore_ascii_case(name.trim())
    };
    let weather = Weather::ALL
        .into_iter()
        .find(|one| named_as(one, weather))?;
    let strength =
        strength.and_then(|name| Strength::ALL.into_iter().find(|one| named_as(one, name)));
    Some((weather, strength))
}

/// Held over what the hour last said, before the weather is reckoned from it.
fn hold_the_sky(
    mut under: ResMut<crate::iso::weather::Under>,
    mut held: ResMut<crate::iso::weather::HeldStrength>,
    mut soaked: ResMut<crate::iso::weather::Soaked>,
) {
    if let Some((weather, strength)) = sky() {
        held.set_if_neq(crate::iso::weather::HeldStrength(strength));
        // A picture is taken seconds in: the puddles a long rain leaves. A
        // run that is watched soaks as the rain does.
        if taking() && weather == rareicon_world::weather::Weather::Rain {
            soaked.set_if_neq(crate::iso::weather::Soaked(1.0));
        }
        under.set_if_neq(crate::iso::weather::Under(
            rareicon_world::weather::Sky::Held(weather),
        ));
    }
}

pub struct ShotPlugin;

impl Plugin for ShotPlugin {
    fn build(&self, app: &mut App) {
        // Held for `grove`'s picture too, which this module doesn't take.
        if hour().is_some() || day().is_some() {
            app.add_systems(Update, hold_the_hour.before(crate::world::clock::tick));
            #[cfg(feature = "host")]
            app.add_systems(
                Update,
                hold_the_hosts_hour
                    .after(hold_the_hour)
                    .before(crate::world::clock::tick),
            );
        }
        if sky().is_some() {
            app.add_systems(
                Update,
                hold_the_sky
                    .after(crate::world::clock::tick)
                    .before(crate::iso::weather::reckon),
            );
        }
        if !taking() {
            return;
        }
        app.add_systems(Update, (take_the_picture, open_the_bag));
        #[cfg(feature = "host")]
        app.add_systems(FixedUpdate, put_the_hosts_body);
    }
}

/// `RAREICON_PANEL=bag` opens the bag for a window shot, once the world is
/// up: the interface is only in one taken with `RAREICON_SHOT_WINDOW`.
fn open_the_bag(time: Res<Time>, mut done: Local<bool>, mut open: ResMut<crate::ui::Open>) {
    if *done || time.elapsed_secs() < 2.0 {
        return;
    }
    *done = true;
    if std::env::var("RAREICON_PANEL").as_deref() == Ok("bag")
        && !open.is_open(crate::ui::Panel::Bag)
    {
        open.toggle(crate::ui::Panel::Bag);
    }
}

fn take_the_picture(
    mut commands: Commands,
    time: Res<Time>,
    mut taken: Local<bool>,
    mut quit: MessageWriter<AppExit>,
    canvas: Res<crate::iso::Canvas>,
    clock: Res<crate::world::daylight::TimeOfDay>,
) {
    if *taken {
        // A frame between shot and quit, or the picture is still in flight.
        if time.elapsed_secs() > settle() + 1.5 {
            quit.write(AppExit::Success);
        }
        return;
    }
    if time.elapsed_secs() < settle() {
        return;
    }
    let to = std::env::var("RAREICON_SHOT").unwrap_or_default();
    // The canvas is the world alone; the interface is drawn over it in the
    // window, already lit.
    if std::env::var_os("RAREICON_SHOT_WINDOW").is_some() {
        commands
            .spawn(Screenshot::primary_window())
            .observe(bevy::render::view::screenshot::save_to_disk(to));
        *taken = true;
        return;
    }
    let light = crate::world::daylight::light_at(clock.clock);
    commands
        .spawn(Screenshot::image(canvas.image.clone()))
        .observe(move |captured: On<ScreenshotCaptured>| save_lit(&captured.image, light, &to));
    *taken = true;
}

/// The canvas is the world before the hour's light: `iso::light` multiplies
/// that over the quad it is shown on, so a picture of the canvas alone was
/// day at any hour.
fn save_lit(image: &Image, light: Vec3, to: &str) {
    let Ok(picture) = image.clone().try_into_dynamic() else {
        error!("the shot is no picture");
        return;
    };
    let mut picture = picture.to_rgb8();
    for pixel in picture.pixels_mut() {
        for (channel, by) in pixel.0.iter_mut().zip(light.to_array()) {
            *channel = lit(*channel, by);
        }
    }
    match picture.save(to) {
        Ok(()) => info!("shot saved to {to}"),
        Err(error) => error!("shot not saved to {to}: {error}"),
    }
}

/// One sRGB channel multiplied by `by` as the shader does, in linear light.
fn lit(channel: u8, by: f32) -> u8 {
    let linear = Color::srgb_u8(channel, 0, 0).to_linear().red * by;
    (Color::linear_rgb(linear, 0.0, 0.0).to_srgba().red * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Untouched by day, darker by night, and never lighter.
    #[test]
    fn a_shot_is_lit_as_the_hour_is() {
        for channel in [0, 1, 64, 128, 200, 255] {
            assert_eq!(lit(channel, 1.0), channel);
            assert!(lit(channel, 0.3) <= channel);
        }
        assert!(lit(200, 0.3) < 150);
        let night = crate::world::daylight::light_at(0.0);
        assert!(night.max_element() < 1.0, "midnight is lit as day: {night}");
    }
}
