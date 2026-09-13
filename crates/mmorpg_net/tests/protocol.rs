//! The protocol has to be registrable by both ends.
//!
//! `MmorpgProtocolPlugin` registers channels, messages and replicated
//! components against resources that lightyear's plugin *groups* insert, not
//! the protocol plugin itself. Adding it without the matching group panics deep
//! inside replication on a resource that was never added.
//!
//! That is not a compile error, and neither end's unit tests build an `App`, so
//! the client shipped a browser bundle that linked, booted, and died before it
//! drew a frame. These two tests are the cheapest place to notice.

use std::time::Duration;

use bevy::prelude::*;
use mmorpg_net::{MmorpgProtocolPlugin, TICK_HZ};

fn tick() -> Duration {
    Duration::from_secs_f64(1.0 / f64::from(TICK_HZ))
}

#[test]
fn a_client_can_register_the_protocol() {
    use lightyear::prelude::client::ClientPlugins;

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(bevy::state::app::StatesPlugin);
    app.add_plugins(ClientPlugins {
        tick_duration: tick(),
    });
    app.add_plugins(MmorpgProtocolPlugin);
    app.finish();
    app.update();
}

#[test]
fn a_server_can_register_the_protocol() {
    use lightyear::prelude::server::ServerPlugins;

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(bevy::state::app::StatesPlugin);
    app.add_plugins(ServerPlugins {
        tick_duration: tick(),
    });
    app.add_plugins(MmorpgProtocolPlugin);
    app.finish();
    app.update();
}
