//! Whose clock it is once there is a server.
//!
//! Alone, [`TimeOfDay`] starts mid-morning and runs from the moment the window
//! opens, and [`Calendar`] counts its midnight wraps. Online that is a second
//! clock: the server has been up for hours and its turtles are asleep, while a
//! client that just joined is having breakfast.
//!
//! So the server sends [`Hour`] -- seconds since the world's epoch, and the tick
//! they are the end of -- and this works out from the latest the server's hour
//! at this frame's own tick as [`ServerHour`], which `world::clock::tick` takes.
//! Ticks are the one count both ends share, so the two agree to the tick
//! rather than to however late a message arrived.
//!
//! [`TimeOfDay`]: crate::world::daylight::TimeOfDay
//! [`Calendar`]: crate::world::calendar::Calendar

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::{Hour, Sky};

use crate::world::clock::ServerHour;

pub struct NetHourPlugin;

impl Plugin for NetHourPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Said>()
            .init_resource::<Sky>()
            .init_resource::<crate::iso::weather::Under>()
            .add_systems(
                Update,
                (hear_hours, reckon)
                    .chain()
                    .before(crate::world::clock::tick),
            );
    }
}

/// The server's last word on the time.
#[derive(Resource, Default)]
struct Said(Option<Hour>);

fn hear_hours(
    mut hours: Query<&mut MessageReceiver<Hour>>,
    mut said: ResMut<Said>,
    mut sky: ResMut<Sky>,
    mut under: ResMut<crate::iso::weather::Under>,
) {
    for mut receiver in hours.iter_mut() {
        if let Some(hour) = receiver.receive().last() {
            said.0 = Some(hour);
            sky.set_if_neq(Sky(hour.sky));
            under.set_if_neq(crate::iso::weather::Under(hour.sky));
        }
    }
}

/// The hour at the end of the last tick run, and as far past it as this frame
/// is: what [`ClockSetAt`](crate::world::clock::ClockSetAt) is then stamped
/// with, so a tick's own hour worked out from the frame's is the server's
/// hour of that tick.
fn reckon(
    said: Res<Said>,
    timeline: Res<LocalTimeline>,
    fixed: Res<Time<Fixed>>,
    mut server: ResMut<ServerHour>,
) {
    let Some(hour) = said.0 else { return };
    server.0 = Some(hour.at(
        timeline.tick().0,
        fixed.timestep().as_secs_f64(),
        fixed.overstep().as_secs_f64(),
    ));
}
