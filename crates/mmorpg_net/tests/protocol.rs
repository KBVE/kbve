//! The protocol has to be registrable by both ends, in either dimension.
//!
//! A `ProtocolPlugin` registers channels, messages and replicated components
//! against resources that lightyear's plugin *groups* insert, not the protocol
//! plugin itself. Adding it without the matching group panics deep inside
//! replication on a resource that was never added.
//!
//! That is not a compile error, and neither end's unit tests build an `App`, so
//! the client shipped a browser bundle that linked, booted, and died before it
//! drew a frame. These tests are the cheapest place to notice.
//!
//! Each dimension is checked separately rather than through a shared helper
//! taking a `Plugin`: the failure being guarded against is one dimension's
//! registration going wrong, and a generic helper that compiles for both is
//! exactly what would hide it.

// The three helpers below are each dimension's, and neither dimension is on by
// default -- a build with no features has the tests but nothing to run them
// against.
#![cfg_attr(
    not(any(feature = "2d", feature = "3d")),
    allow(dead_code, reason = "no dimension to build an app for")
)]

use std::time::Duration;

use bevy::prelude::*;
use mmorpg_net::TICK_HZ;

fn tick() -> Duration {
    Duration::from_secs_f64(1.0 / f64::from(TICK_HZ))
}

fn client_app() -> App {
    use lightyear::prelude::client::ClientPlugins;

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(bevy::state::app::StatesPlugin);
    app.add_plugins(ClientPlugins {
        tick_duration: tick(),
    });
    app
}

fn server_app() -> App {
    use lightyear::prelude::server::ServerPlugins;

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(bevy::state::app::StatesPlugin);
    app.add_plugins(ServerPlugins {
        tick_duration: tick(),
    });
    app
}

#[cfg(feature = "2d")]
mod two_d {
    use super::*;
    use mmorpg_net::dim2::ProtocolPlugin;

    #[test]
    fn a_client_can_register_the_protocol() {
        let mut app = client_app();
        app.add_plugins(ProtocolPlugin);
        app.finish();
        app.update();
    }

    #[test]
    fn a_server_can_register_the_protocol() {
        let mut app = server_app();
        app.add_plugins(ProtocolPlugin);
        app.finish();
        app.update();
    }
}

#[cfg(feature = "3d")]
mod three_d {
    use super::*;
    use mmorpg_net::dim3::ProtocolPlugin;

    #[test]
    fn a_client_can_register_the_protocol() {
        let mut app = client_app();
        app.add_plugins(ProtocolPlugin);
        app.finish();
        app.update();
    }

    #[test]
    fn a_server_can_register_the_protocol() {
        let mut app = server_app();
        app.add_plugins(ProtocolPlugin);
        app.finish();
        app.update();
    }
}
