//! Agones `GameServer` lifecycle, behind the `agones` feature because the SDK
//! needs a sidecar that only exists in a pod. `Ready` is sent once the sockets
//! are bound, not at startup, so no players are routed before they can connect.
//!
//! The one world allocates itself as soon as it is ready, because Agones never
//! deletes an Allocated server: a Fleet update then waits for this process
//! instead of killing it under the players. The Fleet's `allocationOverflow`
//! label is how the process learns it has been superseded: it tells every
//! player the world is closing, and leaves once [`GRACE`] is up or sooner once
//! nobody is on it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agones::Sdk;
use bevy::prelude::*;
use lightyear::prelude::server::Started;
use lightyear::prelude::{Connected, LinkOf, MessageSender};
use mmorpg_net::GameChannel;
use mmorpg_net::dim2::Closing;

use crate::door::Shut;

/// Well inside the Fleet's `periodSeconds`; a ping racing the deadline fails
/// on the first slow moment.
const HEALTH_EVERY: Duration = Duration::from_secs(2);

/// Must match `allocationOverflow` in kube/agones/rareicon/manifests/fleet.yaml.
const SUPERSEDED: &str = "rareicon.com/superseded";

/// From the superseding label to closing every link, players or not. Holding
/// on until they left kept a release off the world for hours.
const GRACE: Duration = Duration::from_secs(60);

/// A reload in flight is back inside this, and is told the world is closing.
const EMPTY_FOR: Duration = Duration::from_secs(10);

/// Atomics because tokio tasks on other threads share them with the game loop.
#[derive(Resource, Clone)]
struct Fate {
    superseded: Arc<AtomicBool>,
    drain: Arc<AtomicBool>,
    leave: Arc<AtomicBool>,
    shut: Arc<AtomicBool>,
}

impl Fate {
    fn leave(&self) {
        self.shut.store(true, Ordering::Release);
        self.leave.store(true, Ordering::Release);
    }
}

pub struct ClusterPlugin;

impl Plugin for ClusterPlugin {
    fn build(&self, app: &mut App) {
        let shut = app
            .world()
            .get_resource::<Shut>()
            .expect("ClusterPlugin must be added after DoorPlugin, which owns the door")
            .0
            .clone();
        let fate = Fate {
            superseded: Arc::default(),
            drain: Arc::default(),
            leave: Arc::default(),
            shut,
        };

        app.insert_resource(fate.clone())
            .init_resource::<Clock>()
            .add_observer(on_listening)
            .add_systems(Update, (judge, warn, leave_when_asked).chain());

        // Connect before listening so an unreachable sidecar shows up at once.
        let runtime = app
            .world()
            .get_resource::<crate::door::Reactor>()
            .expect("ClusterPlugin must be added after DoorPlugin, which owns the runtime")
            .0
            .handle()
            .clone();

        #[cfg(unix)]
        runtime.spawn(leave_on_sigterm(fate.clone()));
        runtime.spawn(attend(fate));
    }
}

/// A static rather than a channel: there is exactly one `Started`, and a
/// channel would need an owner outliving both the observer and the task.
static LISTENING: AtomicBool = AtomicBool::new(false);

fn on_listening(_trigger: On<Add<Started>>) {
    LISTENING.store(true, Ordering::Release);
}

/// SIGTERM's default action kills the process before any client is told.
#[cfg(unix)]
async fn leave_on_sigterm(fate: Fate) {
    use tokio::signal::unix::{SignalKind, signal};

    let mut term = match signal(SignalKind::terminate()) {
        Ok(term) => term,
        Err(error) => {
            warn!("cannot listen for SIGTERM ({error}); a pod deletion will cut players off");
            return;
        }
    };
    if term.recv().await.is_some() {
        info!("SIGTERM; leaving");
        fate.leave();
    }
}

async fn attend(fate: Fate) {
    let mut sdk = match Sdk::new(None, None).await {
        Ok(sdk) => sdk,
        // Not a panic: the image must still run outside a cluster for debugging.
        Err(error) => {
            warn!("no agones sidecar ({error}); running unmanaged");
            return;
        }
    };

    let health = sdk.health_check();
    let pinger = tokio::spawn(async move {
        let mut tick = tokio::time::interval(HEALTH_EVERY);
        loop {
            tick.tick().await;
            if health.send(()).await.is_err() {
                // The health stream ended and cannot be reopened; retrying would spin.
                warn!("the agones health stream closed");
                return;
            }
        }
    });

    // Polling is fine: the wait is bounded by binding two sockets.
    while !LISTENING.load(Ordering::Acquire) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    match sdk.ready().await {
        Ok(()) => info!("told agones this server is ready"),
        Err(error) => error!("could not tell agones we are ready: {error}"),
    }

    // Left Ready, a Fleet update deletes this world with its players in it.
    match sdk.allocate().await {
        Ok(()) => info!("allocated this server to the world"),
        Err(error) => error!("could not allocate; a fleet update will cut players off: {error}"),
    }

    tokio::spawn(watch(sdk.clone(), fate.clone()));

    let mut poll = tokio::time::interval(Duration::from_secs(1));
    while !fate.drain.load(Ordering::Acquire) {
        poll.tick().await;
    }

    // Before Shutdown, so nobody is handed this world while it is deleted.
    fate.shut.store(true, Ordering::Release);
    match sdk.shutdown().await {
        Ok(()) => info!("told agones this server is done"),
        // Exiting anyway: Agones replaces a server whose process has gone.
        Err(error) => error!("could not tell agones we are done: {error}"),
    }
    fate.leave();
    pinger.abort();
}

async fn watch(mut sdk: Sdk, fate: Fate) {
    let mut stream = match sdk.watch_gameserver().await {
        Ok(stream) => stream,
        Err(error) => {
            error!("could not watch the gameserver: {error}");
            return;
        }
    };

    while let Ok(Some(gameserver)) = stream.message().await {
        let superseded = gameserver
            .object_meta
            .as_ref()
            .is_some_and(|meta| meta.labels.contains_key(SUPERSEDED));
        if superseded && !fate.superseded.swap(true, Ordering::AcqRel) {
            info!("a newer fleet template is waiting; closing in {GRACE:?}");
        }

        let state = gameserver
            .status
            .as_ref()
            .map(|status| status.state.as_str())
            .unwrap_or_default();

        if state == "Shutdown" {
            info!("agones asked this server to shut down");
            fate.leave();
            return;
        }
    }
}

#[derive(Resource, Default)]
struct Clock {
    superseded: Option<Instant>,
    empty: Option<Instant>,
}

/// A link already told the world is closing.
#[derive(Component)]
struct Warned;

type Unwarned = (With<Connected>, Without<Warned>);

/// Counts links rather than characters, so a player still loading is present.
fn judge(
    fate: Res<Fate>,
    players: Query<(), (With<LinkOf>, With<Connected>)>,
    mut clock: ResMut<Clock>,
) {
    if !fate.superseded.load(Ordering::Acquire) || fate.drain.load(Ordering::Acquire) {
        return;
    }

    let now = Instant::now();
    let superseded = *clock.superseded.get_or_insert(now);
    clock.empty = if players.is_empty() {
        Some(clock.empty.unwrap_or(now))
    } else {
        None
    };

    if leaves(now - superseded, clock.empty.map(|since| now - since)) {
        info!("draining: {} players online", players.iter().count());
        fate.drain.store(true, Ordering::Release);
    }
}

fn leaves(superseded_for: Duration, empty_for: Option<Duration>) -> bool {
    superseded_for >= GRACE || empty_for.is_some_and(|empty| empty >= EMPTY_FOR)
}

/// What a link is told is left, so a player arriving late counts down to the
/// same moment as everybody else.
fn left(superseded_for: Duration) -> Duration {
    GRACE.saturating_sub(superseded_for)
}

/// Every link once: those on the world when it was superseded, and each one
/// that connects after.
fn warn(
    clock: Res<Clock>,
    mut unwarned: Query<(Entity, &mut MessageSender<Closing>), Unwarned>,
    mut commands: Commands,
) {
    let Some(since) = clock.superseded else {
        return;
    };
    let closing = Closing {
        in_secs: left(since.elapsed()).as_secs_f32(),
    };
    for (link, mut sender) in &mut unwarned {
        sender.send::<GameChannel>(closing);
        commands.entity(link).insert(Warned);
    }
}

/// Through bevy's exit rather than `process::exit`, so clients are told.
fn leave_when_asked(fate: Res<Fate>, mut exit: MessageWriter<AppExit>) {
    if fate.leave.load(Ordering::Acquire) {
        exit.write(AppExit::Success);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn a_world_with_players_closes_when_the_grace_is_up() {
        assert!(!leaves(Duration::ZERO, None));
        assert!(!leaves(GRACE - SECOND, None));
        assert!(leaves(GRACE, None));
        assert!(leaves(3 * 60 * MINUTE, None));
    }

    #[test]
    fn an_empty_world_waits_out_a_reload_before_leaving() {
        assert!(!leaves(SECOND, Some(Duration::ZERO)));
        assert!(!leaves(SECOND, Some(EMPTY_FOR - SECOND)));
        assert!(leaves(EMPTY_FOR, Some(EMPTY_FOR)));
    }

    #[test]
    fn an_empty_world_leaves_before_the_grace_is_up() {
        assert!(EMPTY_FOR < GRACE);
        assert!(leaves(EMPTY_FOR, Some(EMPTY_FOR)) && !leaves(EMPTY_FOR, None));
    }

    #[test]
    fn a_late_arrival_is_told_what_is_left_not_the_whole_grace() {
        assert_eq!(left(Duration::ZERO), GRACE);
        assert_eq!(left(GRACE - 20 * SECOND), 20 * SECOND);
        assert_eq!(left(GRACE + MINUTE), Duration::ZERO);
    }
}
