use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Child;
use tokio::sync::mpsc;

use super::tmux_client;

pub const MONITOR_SESSION: &str = "__handy_monitor";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notification {
    SessionsChanged,
    SessionChanged,
    SessionRenamed,
    SessionClosed,
    SessionWindowChanged,
    WindowAdd,
    WindowClose,
    WindowRenamed,
    Exit,
}

#[derive(Debug, Default)]
pub struct ControlParser {
    in_block: bool,
}

impl ControlParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn parse_line(&mut self, line: &str) -> Option<Notification> {
        if self.in_block {
            if line.starts_with("%end") || line.starts_with("%error") {
                self.in_block = false;
            }
            return None;
        }
        if line.starts_with("%begin") {
            self.in_block = true;
            return None;
        }

        let word = line.split_whitespace().next()?;
        match word {
            "%sessions-changed" => Some(Notification::SessionsChanged),
            "%session-changed" => Some(Notification::SessionChanged),
            "%session-renamed" => Some(Notification::SessionRenamed),
            "%session-closed" => Some(Notification::SessionClosed),
            "%session-window-changed" => Some(Notification::SessionWindowChanged),
            "%window-add" => Some(Notification::WindowAdd),
            "%window-close" => Some(Notification::WindowClose),
            "%window-renamed" => Some(Notification::WindowRenamed),
            "%exit" => Some(Notification::Exit),
            _ => None,
        }
    }
}

pub struct ControlClientGuard {
    child: Child,
}

impl Drop for ControlClientGuard {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
    }
}

pub async fn ensure_monitor_session() -> Result<(), String> {
    let made =
        tokio::task::spawn_blocking(|| tmux_client::new_session(&["-d", "-s", MONITOR_SESSION]));
    let output = made
        .await
        .map_err(|e| e.to_string())
        .flatten()
        .map_err(|e| format!("Failed to create monitor session: {}", e))?;

    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    if stderr.contains("already exists") || stderr.contains("duplicate session") {
        return Ok(());
    }
    Err(format!("Failed to create monitor session: {}", stderr))
}

pub fn spawn_control_client(
) -> Result<(ControlClientGuard, mpsc::UnboundedReceiver<Notification>), String> {
    let mut child = tmux_client::control(MONITOR_SESSION)
        .map_err(|e| format!("Failed to spawn tmux control client: {}", e))?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "No stdout on tmux control client".to_string())?;

    let (tx, rx) = mpsc::unbounded_channel();

    tokio::spawn(async move {
        let mut parser = ControlParser::new();
        let mut lines = BufReader::new(stdout).lines();
        let mut greeted = false;
        loop {
            let line = if greeted {
                lines.next_line().await
            } else {
                tokio::time::timeout(tmux_client::LIMIT, lines.next_line())
                    .await
                    .unwrap_or(Ok(None))
            };
            greeted = true;
            match line {
                Ok(Some(line)) => {
                    if let Some(notif) = parser.parse_line(&line) {
                        let is_exit = notif == Notification::Exit;
                        if tx.send(notif).is_err() || is_exit {
                            break;
                        }
                    }
                }
                Ok(None) | Err(_) => {
                    let _ = tx.send(Notification::Exit);
                    break;
                }
            }
        }
    });

    Ok((ControlClientGuard { child }, rx))
}

#[cfg(test)]
mod tests {
    use super::super::tmux_client::stand_in::Private;
    use super::*;
    use std::time::Duration;

    const ENOUGH: Duration = Duration::from_secs(30);

    /// The monitor client of an app that dies with output unread: its ends of the pipes close.
    #[tokio::test]
    async fn the_monitor_client_ends_with_the_app() {
        let _server = Private::new();
        let made = tmux_client::new_session(&["-d", "-s", MONITOR_SESSION]);
        assert!(made.is_ok_and(|o| o.status.success()));
        let mut client = tmux_client::control(MONITOR_SESSION).unwrap();
        let stdin = client.stdin.take();
        let mut lines = BufReader::new(client.stdout.take().unwrap()).lines();
        let mut attached = false;
        while !attached {
            let line = tokio::time::timeout(ENOUGH, lines.next_line()).await;
            let line = line.unwrap().unwrap().expect("the client ended by itself");
            attached = line.starts_with("%session-changed");
        }
        // Not waited for to its end: tmux may stop reading a pane whose client does not read.
        let flood = "yes | head -c 1000000 & sleep 1; tmux wait-for -S flooded; sleep 60";
        tmux_client::run_ok(&["respawn-pane", "-k", "-t", MONITOR_SESSION, flood]).unwrap();
        tmux_client::run_ok(&["wait-for", "flooded"]).unwrap();
        assert!(client.try_wait().unwrap().is_none());
        drop((stdin, lines));
        let ended = tokio::time::timeout(ENOUGH, client.wait()).await;
        assert!(ended.is_ok(), "the client outlives the app");
        let left = tmux_client::run_ok(&["list-clients"]).unwrap();
        assert!(left.stdout.is_empty(), "{left:?}");
    }

    #[test]
    fn lifecycle_notifications_parse() {
        let mut p = ControlParser::new();
        assert_eq!(
            p.parse_line("%sessions-changed"),
            Some(Notification::SessionsChanged)
        );
        assert_eq!(
            p.parse_line("%session-changed $3 handy-agent-42"),
            Some(Notification::SessionChanged)
        );
        assert_eq!(
            p.parse_line("%session-closed $3"),
            Some(Notification::SessionClosed)
        );
        assert_eq!(
            p.parse_line("%window-renamed @1 build"),
            Some(Notification::WindowRenamed)
        );
        assert_eq!(p.parse_line("%exit"), Some(Notification::Exit));
    }

    #[test]
    fn output_and_unknown_lines_are_ignored() {
        let mut p = ControlParser::new();
        assert_eq!(p.parse_line("%output %5 hello\\033[31m"), None);
        assert_eq!(p.parse_line("%layout-change @1 abcd"), None);
        assert_eq!(p.parse_line(""), None);
        assert_eq!(p.parse_line("plain text"), None);
    }

    #[test]
    fn command_block_interior_is_swallowed() {
        let mut p = ControlParser::new();
        assert_eq!(p.parse_line("%begin 1622 1 0"), None);
        assert_eq!(p.parse_line("%sessions-changed"), None);
        assert_eq!(p.parse_line("some output"), None);
        assert_eq!(p.parse_line("%end 1622 1 0"), None);
        assert_eq!(
            p.parse_line("%sessions-changed"),
            Some(Notification::SessionsChanged)
        );
    }

    #[test]
    fn error_block_terminates_too() {
        let mut p = ControlParser::new();
        assert_eq!(p.parse_line("%begin 1622 1 0"), None);
        assert_eq!(p.parse_line("%error 1622 1 0"), None);
        assert_eq!(
            p.parse_line("%session-closed $1"),
            Some(Notification::SessionClosed)
        );
    }
}
