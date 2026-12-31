//! The deployed server: [`RareiconServer`] behind real sockets, an HTTP door
//! and, under Agones, the cluster's lifecycle. See the library for the game.

use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::prelude::*;
use lightyear::prelude::server::ServerPlugins;
use mmorpg_net::{TICK_HZ, dim2};
use rareicon_server::vault::{self, Sqlite, Vault};
use rareicon_server::{DoorPlugin, ListenPlugin, RareiconServer, ReportPlugin, TickPlugin};

fn main() {
    // Anything else is refused: a second world started beside the live one
    // would share its hostname, and so its lease on the save.
    match std::env::args().nth(1).as_deref() {
        None => {}
        Some("export") => {
            if let Err(fault) = export_the_save() {
                eprintln!("could not export the save: {fault}");
                std::process::exit(1);
            }
            return;
        }
        Some(other) => {
            eprintln!("unknown argument {other:?}; the only one is `export`");
            std::process::exit(2);
        }
    }

    let tick = Duration::from_secs_f64(1.0 / f64::from(TICK_HZ));

    let mut app = App::new();

    app
        // `MinimalPlugins` has no runner that ever sleeps: on its own this
        // process would spin a core flat out to produce thirty ticks a second.
        // The loop is pinned to the tick instead, which is also what makes the
        // server's clock the same clock the protocol is written against.
        .add_plugins(MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(tick)))
        .add_plugins(bevy::state::app::StatesPlugin)
        .add_plugins(bevy::log::LogPlugin::default())
        // Order matters and is checked at runtime, not compile time: the
        // plugin group first, then the protocol, then the server entity. The
        // protocol registers against resources the group inserts, and the
        // entity is spawned against a protocol that has to already be there.
        .add_plugins(ServerPlugins {
            tick_duration: tick,
        })
        // Rooms are not in the server group: without this the `Rooms` that
        // `sight` writes are inert and everybody is replicated to everybody.
        .add_plugins(lightyear::prelude::RoomPlugin)
        .add_plugins(dim2::ProtocolPlugin)
        // `door` first: it owns the tokio runtime that `report` and `cluster`
        // spawn onto, and a plugin cannot ask for a resource a later plugin
        // inserts.
        .add_plugins((DoorPlugin, ListenPlugin, ReportPlugin, RareiconServer))
        .add_plugins(TickPlugin { budget: tick });

    #[cfg(feature = "agones")]
    app.add_plugins(rareicon_server::ClusterPlugin);

    if let Some(vault) = saved_world() {
        app.insert_resource(vault);
    }

    app.run();
}

/// A `Recreate` fleet closes the old world first, so this only ever waits out a
/// crashed one's lease. Refused, the pod is simply started again.
const WAIT_FOR_THE_SAVE: Duration = Duration::from_secs(45);

/// Leaves rather than runs on without it: a world that looks saved and is not
/// is worse than one that does not start.
fn saved_world() -> Option<Vault> {
    let path = std::env::var_os("RAREICON_SAVE_PATH")?;
    let owner = std::env::var("HOSTNAME").unwrap_or_else(|_| std::process::id().to_string());
    match Sqlite::open(Path::new(&path), &owner, WAIT_FOR_THE_SAVE) {
        Ok(shelf) => {
            if let Err(fault) = vault::clear(Path::new(&path)) {
                warn!("could not clear what an export left: {fault}");
            }
            Some(Vault::new(Arc::new(shelf)))
        }
        Err(refused) => {
            error!("could not open the save: {refused}");
            std::process::exit(1);
        }
    }
}

/// A consistent copy of the save to stdout, for a backup to carry off the
/// node: the image has no shell or `tar` to copy the file with.
fn export_the_save() -> Result<(), String> {
    let live = std::env::var_os("RAREICON_SAVE_PATH").ok_or("RAREICON_SAVE_PATH is not set")?;
    vault::send(Path::new(&live), &mut io::stdout().lock()).map_err(|fault| fault.to_string())
}
