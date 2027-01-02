use std::net::SocketAddr;

use opsz_server::{horde, world};
use simgrid::ServerState;
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tracing_subscriber::EnvFilter;

const MAX_PLAYERS: usize = 16;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,opsz_server=debug,simgrid=debug".into()),
        )
        .init();

    let addr: SocketAddr = var("OPSZ_ADDR")
        .unwrap_or_else(|| "127.0.0.1:7985".into())
        .parse()?;
    let seed: u64 = var("OPSZ_SEED").map_or(Ok(0x2E7A), |s| s.parse())?;
    let zombies: usize = var("OPSZ_ZOMBIES").map_or(Ok(horde::ZOMBIES), |s| s.parse())?;
    let secret = var("SUPABASE_JWT_SECRET").unwrap_or_default().into_bytes();
    if secret.is_empty() && !addr.ip().is_loopback() {
        return Err("OPSZ_ADDR is open to others, so SUPABASE_JWT_SECRET must be set".into());
    }

    let (out_tx, out_rx) = mpsc::unbounded_channel();
    let (input_tx, input_rx) = mpsc::unbounded_channel();
    let registry = world::registry();
    let state = ServerState::new(input_tx, seed, secret, true, MAX_PLAYERS)
        .with_registry(registry.entries());
    state.spawn_event_router(out_rx);

    // An App cannot move between threads, so it is made on the one it runs on.
    let roster = state.roster.clone();
    let sim = tokio::task::spawn_blocking(move || {
        let mut app = simgrid::build_app(
            out_tx,
            input_rx,
            roster,
            seed,
            world::config(),
            world::map(),
            registry,
        );
        world::plugin(&mut app, zombies);
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("the simulation's runtime starts")
            .block_on(simgrid::run_sim_loop(app));
    });

    let listener = TcpListener::bind(addr).await?;
    tracing::info!(%addr, seed, zombies, "opsz-server listening");
    tokio::select! {
        served = axum::serve(listener, simgrid::router(state)) => served?,
        ended = sim => {
            ended?;
            return Err("the simulation stopped".into());
        }
        () = told_to_stop() => {}
    }
    // The simulation's thread has no end of its own, and a runtime waits for it.
    std::process::exit(0);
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
