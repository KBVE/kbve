use std::collections::HashMap;
use std::future::Future;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::sync::{mpsc, watch};
use tokio::time::MissedTickBehavior;

use super::control::{self, Notification};
use super::detector::hysteresis::Smoother;
use super::detector::{AgentActivity, DetectContext, DetectorRegistry};
use super::research::{self, RESEARCH_SESSION};
use super::tmux::{self, AgentMetadata, SessionStatus, TmuxSession};
use super::tmux_client;

const REFRESH_INTERVAL: Duration = Duration::from_secs(2);

/// What the actor tells the app.
pub enum Event<'a> {
    /// Why the sessions could not be read, or that they can be again.
    Trouble(&'a Option<String>),
    Sessions(&'a [TmuxSession]),
}

pub enum ActorCommand {
    Refresh,
}

#[derive(Clone)]
pub struct DevOpsActorHandle {
    cmd_tx: mpsc::UnboundedSender<ActorCommand>,
    snapshot_rx: watch::Receiver<Option<Vec<TmuxSession>>>,
}

impl DevOpsActorHandle {
    pub fn sessions(&self) -> Option<Vec<TmuxSession>> {
        self.snapshot_rx.borrow().clone()
    }

    pub fn poke(&self) {
        let _ = self.cmd_tx.send(ActorCommand::Refresh);
    }
}

/// What one refresh leaves for the next.
#[derive(Default)]
struct Watch {
    registry: DetectorRegistry,
    smoothers: HashMap<String, Smoother>,
    metadata: HashMap<String, AgentMetadata>,
}

/// The actor's handle, and the actor, to be spawned on a tokio runtime.
pub fn new(
    tell: impl Fn(Event) + Send + 'static,
) -> (DevOpsActorHandle, impl Future<Output = ()> + Send) {
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (snapshot_tx, snapshot_rx) = watch::channel(None);
    let handle = DevOpsActorHandle {
        cmd_tx,
        snapshot_rx,
    };
    (handle, run(tell, cmd_rx, snapshot_tx))
}

async fn run(
    tell: impl Fn(Event) + Send + 'static,
    mut cmd_rx: mpsc::UnboundedReceiver<ActorCommand>,
    snapshot_tx: watch::Sender<Option<Vec<TmuxSession>>>,
) {
    let mut watch = Watch::default();
    let mut trouble: Option<String> = None;
    let mut last_published: Option<Vec<TmuxSession>> = None;

    let mut tick = tokio::time::interval(REFRESH_INTERVAL);
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);

    let (mut control_guard, mut notif_rx) = match control::ensure_monitor_session().await {
        Ok(()) => match control::spawn_control_client() {
            Ok((guard, rx)) => (Some(guard), Some(rx)),
            Err(e) => {
                log::warn!("tmux control client unavailable, polling only: {}", e);
                (None, None)
            }
        },
        Err(e) => {
            log::warn!("tmux monitor session unavailable, polling only: {}", e);
            (None, None)
        }
    };

    loop {
        tokio::select! {
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(ActorCommand::Refresh) => {}
                    None => break,
                }
            }
            notif = recv_notification(&mut notif_rx) => {
                match notif {
                    Some(Notification::Exit) | None => {
                        log::warn!("tmux control client exited, polling only");
                        notif_rx = None;
                        control_guard.take();
                        continue;
                    }
                    Some(_) => {}
                }
            }
            _ = tick.tick() => {}
        }

        let refreshed = tokio::task::spawn_blocking(move || {
            let sessions = watch.refresh();
            (watch, sessions)
        });
        let sessions = match refreshed.await {
            Ok((kept, sessions)) => {
                watch = kept;
                sessions
            }
            Err(e) => {
                watch = Watch::default();
                Err(format!("session refresh failed: {e}"))
            }
        };
        let now = sessions.as_ref().err().cloned();
        if trouble != now {
            if let Some(e) = &now {
                log::warn!("sessions not read, keeping the last known: {e}");
            }
            tell(Event::Trouble(&now));
            trouble = now;
        }
        let Ok(sessions) = sessions else { continue };

        if last_published.as_ref() != Some(&sessions) {
            last_published = Some(sessions.clone());
            let _ = snapshot_tx.send(Some(sessions.clone()));
            tell(Event::Sessions(&sessions));
        }
    }
}

async fn recv_notification(
    rx: &mut Option<mpsc::UnboundedReceiver<Notification>>,
) -> Option<Notification> {
    match rx {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

impl Watch {
    /// The sessions as they are now; an error when tmux did not tell.
    fn refresh(&mut self) -> Result<Vec<TmuxSession>, String> {
        tmux_client::one_poll(|| self.read())
    }

    fn read(&mut self) -> Result<Vec<TmuxSession>, String> {
        let Watch {
            registry,
            smoothers,
            metadata: metadata_cache,
        } = self;
        let rows = tmux::session_rows()?;

        let live: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        smoothers.retain(|name, _| live.contains(&name.as_str()));
        metadata_cache.retain(|name, _| live.contains(&name.as_str()));

        let mut sessions = Vec::with_capacity(rows.len());
        for row in rows {
            let metadata = match metadata_cache.get(&row.name) {
                Some(m) => Some(m.clone()),
                None => {
                    let fetched = tmux::session_metadata(&row.name)?;
                    if let Some(m) = &fetched {
                        metadata_cache.insert(row.name.clone(), m.clone());
                    }
                    fetched
                }
            };

            let activity = if row.name.starts_with(tmux::SESSION_PREFIX) {
                let ansi = tmux::capture_screen(&row.name)?;
                let plain = super::detector::strip_ansi(&ansi);
                let last_activity = row
                    .activity
                    .map(|secs| UNIX_EPOCH + Duration::from_secs(secs));
                let smoother = smoothers.entry(row.name.clone()).or_default();
                let ctx = DetectContext::from_parts(
                    &ansi,
                    &plain,
                    last_activity,
                    SystemTime::now(),
                    Some(smoother.current()),
                    &row.name,
                    Some(row.pane_title.as_str()).filter(|t| !t.is_empty()),
                    Some(row.pane_command.as_str()).filter(|c| !c.is_empty()),
                );
                let raw = registry.detect(&ctx);
                let smoothed = smoother.observe(raw);
                Some(match smoothed {
                    AgentActivity::Unknown => AgentActivity::Idle,
                    other => other,
                })
            } else if row.name.starts_with(RESEARCH_SESSION) {
                let done = research::done(&row.name, row.created).or_else(|_| {
                    tmux::answering()?;
                    Ok::<bool, String>(false)
                })?;
                let smoother = smoothers.entry(row.name.clone()).or_default();
                Some(smoother.observe(if done {
                    AgentActivity::Done
                } else {
                    AgentActivity::Running
                }))
            } else {
                None
            };

            let status = match activity {
                Some(AgentActivity::Idle) | Some(AgentActivity::Done) => {
                    if tmux::is_shell(&row.pane_command) {
                        SessionStatus::Stopped
                    } else {
                        SessionStatus::Running
                    }
                }
                Some(_) => SessionStatus::Running,
                None => {
                    if tmux::is_shell(&row.pane_command) {
                        SessionStatus::Stopped
                    } else {
                        SessionStatus::Running
                    }
                }
            };

            sessions.push(TmuxSession {
                name: row.name,
                attached: row.attached,
                windows: row.windows,
                created: row.created,
                metadata,
                status,
                activity,
            });
        }

        Ok(sessions)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tmux_client::stand_in::{StandIn, NEVER};
    use super::*;

    #[test]
    fn a_silent_server_leaves_the_known_sessions_as_they_were() {
        let row = "handy-agent-1|||0|||1|||5|||6|||t|||zsh";
        let answers = format!("case \"$*\" in *list-sessions*) echo '{row}';; esac");
        let tmux = StandIn::new(&answers);
        let mut watch = Watch::default();
        assert_eq!(watch.refresh().unwrap().len(), 1);
        tmux.plays(NEVER);
        assert!(watch.refresh().is_err());
        assert!(watch.metadata.contains_key("handy-agent-1"));
        assert!(watch.smoothers.contains_key("handy-agent-1"));
    }
}
