mod save;

use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use bevy::app::App;
use opsz_server::{horde, world};
use simgrid::{PlayerPersistSink, PlayerStore, Roster, SIM_TICK_HZ, ServerState};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};
use tokio::time::{MissedTickBehavior, interval};
use tracing_subscriber::EnvFilter;

const MAX_PLAYERS: usize = 16;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,opsz_server=debug,simgrid=debug".into()),
        )
        .init();

    let addr: SocketAddr = var("OPSZ_ADDR")
        .unwrap_or_else(|| "127.0.0.1:7985".into())
        .parse()?;
    let secret = var("SUPABASE_JWT_SECRET").unwrap_or_default().into_bytes();
    if secret.is_empty() && !addr.ip().is_loopback() {
        return Err("OPSZ_ADDR is open to others, so SUPABASE_JWT_SECRET must be set".into());
    }
    let requested_seed = var("OPSZ_SEED").map(|s| s.parse::<u64>()).transpose()?;
    let db_path = var("OPSZ_DB_PATH").unwrap_or_else(|| "opsz.sqlite3".into());
    let db = save::SaveDb::open(Path::new(&db_path), requested_seed).await?;
    let seed = db.seed();
    let saved_players = db.load_all().await?;
    let zombies: usize = var("OPSZ_ZOMBIES").map_or(Ok(horde::ZOMBIES), |s| s.parse())?;
    let listener = TcpListener::bind(addr).await?;

    let (out_tx, out_rx) = mpsc::unbounded_channel();
    let (input_tx, input_rx) = mpsc::unbounded_channel();
    let registry = world::registry();
    let state = ServerState::new(input_tx, seed, secret, true, MAX_PLAYERS)
        .with_registry(registry.entries());
    state.spawn_event_router(out_rx);
    let (save_tx, save_rx) = mpsc::channel(256);
    let mut writer = tokio::spawn(async move { db.write_from(save_rx).await });
    let (stop_tx, mut stop_rx) = watch::channel(false);

    // An App cannot move between threads, so it is made on the one it runs on.
    let roster = state.roster.clone();
    let mut sim = tokio::task::spawn_blocking(move || {
        let mut app = simgrid::build_app(
            out_tx,
            input_rx,
            roster.clone(),
            seed,
            world::config(),
            world::map(),
            registry,
        );
        for (name, saved) in saved_players {
            app.world_mut()
                .resource_mut::<PlayerStore>()
                .seed(name, saved);
        }
        app.world_mut().resource_mut::<PlayerPersistSink>().0 = Some(save_tx);
        world::plugin(&mut app, zombies);
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("the simulation's runtime starts")
            .block_on(async {
                let mut ticker = interval(Duration::from_millis(1000 / SIM_TICK_HZ as u64));
                ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
                loop {
                    tokio::select! {
                        changed = stop_rx.changed() => {
                            if changed.is_err() || *stop_rx.borrow() { break; }
                        }
                        _ = ticker.tick() => app.update(),
                    }
                }
            });
        save_online(&mut app, &roster);
    });

    tracing::info!(%addr, seed, zombies, "opsz-server listening");
    let mut sim_result = None;
    let mut writer_result = None;
    let stopped = tokio::select! {
        served = axum::serve(listener, simgrid::router(state)) => {
            Some(format!("the listener stopped: {served:?}"))
        }
        ended = &mut sim => {
            sim_result = Some(ended);
            Some("the simulation stopped".to_string())
        }
        ended = &mut writer => {
            writer_result = Some(ended);
            Some("the save writer stopped".to_string())
        }
        () = told_to_stop() => None,
    };
    stop_tx.send_replace(true);
    match sim_result {
        Some(result) => result?,
        None => sim.await?,
    }
    match writer_result {
        Some(result) => result??,
        None => writer.await??,
    }
    if let Some(reason) = stopped {
        return Err(std::io::Error::other(reason).into());
    }
    Ok(())
}

fn save_online(app: &mut App, roster: &Arc<RwLock<Roster>>) {
    let slots = roster.read().map(|r| r.active_slots()).unwrap_or_default();
    if let Ok(mut roster) = roster.write() {
        for slot in slots {
            roster.unseat(slot);
        }
    }
    app.update();
}

fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

async fn told_to_stop() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = term.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::prelude::*;
    use simgrid::{Health, PlayerSlotTag};

    #[test]
    fn shutdown_harvests_online_character() {
        let (out, _heard) = mpsc::unbounded_channel();
        let (_inputs, rx) = mpsc::unbounded_channel();
        let roster = Arc::new(RwLock::new(Roster::new(1)));
        roster.write().unwrap().seat("Ada").unwrap();
        let mut app = simgrid::build_app(
            out,
            rx,
            roster.clone(),
            7,
            world::config(),
            world::map(),
            world::registry(),
        );
        let (tx, mut saved) = mpsc::channel(8);
        app.world_mut().resource_mut::<PlayerPersistSink>().0 = Some(tx);
        world::plugin(&mut app, 0);
        app.update();
        let mut players = app
            .world_mut()
            .query_filtered::<&mut Health, With<PlayerSlotTag>>();
        for mut health in players.iter_mut(app.world_mut()) {
            health.hp = 41;
        }
        save_online(&mut app, &roster);
        assert_eq!(saved.try_recv().unwrap().1.hp, 41);
    }
}
