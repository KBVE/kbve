mod bots;
mod duel;
mod horde;
mod noise;
mod world;

use std::net::SocketAddr;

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

#[cfg(test)]
mod tests {
    use bevy::prelude::*;
    use simgrid::proto::{Input, PlayerSlot, ServerEvent, Tile};
    use simgrid::{FloatMove, GridPos, Health, PetRoster, PlayerSlotTag};
    use tokio::sync::mpsc;

    use super::*;

    pub struct Town {
        pub app: App,
        inputs: mpsc::UnboundedSender<simgrid::SlotInput>,
        _heard: mpsc::UnboundedReceiver<ServerEvent>,
    }

    pub fn town(zombies: usize) -> Town {
        let (out, heard) = mpsc::unbounded_channel();
        let (inputs, rx) = mpsc::unbounded_channel();
        let state = ServerState::new(inputs.clone(), 7, Vec::new(), true, 4);
        let mut app = simgrid::build_app(
            out,
            rx,
            state.roster,
            7,
            world::config(),
            world::map(),
            world::registry(),
        );
        world::plugin(&mut app, zombies);
        Town {
            app,
            inputs,
            _heard: heard,
        }
    }

    impl Town {
        pub fn player(&mut self, x: i32, y: i32) -> Entity {
            let tile = Tile::new(x, y);
            self.app
                .world_mut()
                .spawn((
                    PlayerSlotTag(PlayerSlot(0)),
                    GridPos::at(tile),
                    FloatMove::at(tile),
                    simgrid::IntentBuffer::default(),
                    Health {
                        hp: 100,
                        max_hp: 100,
                    },
                    PetRoster::default(),
                ))
                .insert((
                    simgrid::Inventory::default(),
                    simgrid::Equipped::default(),
                    simgrid::CombatStats { attack: 7 },
                    simgrid::Defense(0),
                    simgrid::XpState { level: 1, xp: 0 },
                    simgrid::StatusEffects::default(),
                ))
                .id()
        }

        pub fn hp(&self, who: Entity) -> i32 {
            self.app.world().get::<Health>(who).unwrap().hp
        }

        pub fn send(&self, input: Input) {
            self.inputs.send((PlayerSlot(0), input)).unwrap();
        }

        pub fn run(&mut self, ticks: u32) {
            for _ in 0..ticks {
                self.app.update();
            }
        }
    }
}
