//! Keeps a [`SharedInventory`] filled from `machine.machines`, read as the
//! `machine_reader` login.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio_postgres::Client;
use tracing::{info, warn};

use crate::auth::machine_access::{Inventory, Machine, SharedInventory};

pub const REFRESH: Duration = Duration::from_secs(30);
const ATTEMPT: Duration = Duration::from_secs(10);

const SELECT: &str = "SELECT slug, kind::text, upstream_ref, status::text, staff_caps, rental_caps, seats FROM machine.machines";

async fn connect(url: &str) -> Result<Client, String> {
    let tls = super::pg::make_rustls_connector().map_err(|e| e.to_string())?;
    let (client, conn) = tokio_postgres::connect(url, tls)
        .await
        .map_err(|e| e.to_string())?;
    tokio::spawn(async move {
        if let Err(e) = conn.await {
            warn!(error = %e, "machine inventory connection closed");
        }
    });
    Ok(client)
}

fn machine(r: &tokio_postgres::Row) -> Result<Machine, String> {
    let get = |e: tokio_postgres::Error| e.to_string();
    let slug: String = r.try_get(0).map_err(get)?;
    Machine::from_row(
        &slug,
        r.try_get(1).map_err(get)?,
        r.try_get(2).map_err(get)?,
        r.try_get(3).map_err(get)?,
        r.try_get(4).map_err(get)?,
        r.try_get(5).map_err(get)?,
        r.try_get(6).map_err(get)?,
    )
    .ok_or_else(|| format!("{slug}: unknown kind, status or mask"))
}

/// A row this build cannot read is left out, so its machine is unknown and
/// refused; the rest load.
fn keep(rows: impl IntoIterator<Item = Result<Machine, String>>) -> Inventory {
    Inventory::new(rows.into_iter().filter_map(|r| {
        r.inspect_err(|e| warn!(error = %e, "machine row skipped"))
            .ok()
    }))
}

async fn read(client: &Client) -> Result<Inventory, String> {
    let rows = client.query(SELECT, &[]).await.map_err(|e| e.to_string())?;
    Ok(keep(rows.iter().map(machine)))
}

/// Reads the inventory now and every `every` after, for the life of the process.
pub fn spawn(
    url: String,
    shared: Arc<SharedInventory>,
    every: Duration,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut client: Option<Client> = None;
        let mut tick = tokio::time::interval(every);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut last_error: Option<String> = None;
        loop {
            tick.tick().await;
            let attempt = async {
                if client.as_ref().is_none_or(|c| c.is_closed()) {
                    client = Some(connect(&url).await?);
                }
                match client.as_ref() {
                    Some(c) => read(c).await,
                    None => Err("no connection".to_string()),
                }
            };
            match tokio::time::timeout(ATTEMPT, attempt).await {
                Ok(Ok(inv)) => {
                    if last_error.take().is_some() {
                        info!(machines = inv.len(), "machine inventory read again");
                    }
                    shared.store(inv, Instant::now());
                }
                Ok(Err(e)) => {
                    client = None;
                    shared.failed();
                    if last_error.as_deref() != Some(e.as_str()) {
                        warn!(error = %e, "machine inventory read failed");
                    }
                    last_error = Some(e);
                }
                Err(_) => {
                    client = None;
                    shared.failed();
                    warn!("machine inventory read timed out");
                    last_error = Some("timeout".into());
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::machine_access::Kind;

    #[test]
    fn a_row_it_cannot_read_is_skipped_and_the_rest_load() {
        let row = |slug: &str, kind: &str, status: &str, caps: i32| {
            Machine::from_row(slug, kind, "angelscript/x", status, caps, 0, 1)
                .ok_or_else(|| format!("{slug}: unknown kind, status or mask"))
        };
        let inv = keep([
            row("good", "kubevirt_vm", "active", 3),
            row("odd-kind", "bare_metal", "active", 3),
            row("odd-status", "kubevirt_vm", "leased", 3),
            row("odd-mask", "kubevirt_vm", "active", 256),
            Err("column type".into()),
        ]);
        assert_eq!(inv.len(), 1);
        assert!(
            inv.by_slug("good")
                .is_some_and(|m| m.kind == Kind::KubevirtVm)
        );
        assert!(inv.by_slug("odd-kind").is_none());
    }

    #[test]
    fn refreshes_well_inside_the_stale_window() {
        assert!(REFRESH * 5 <= crate::auth::machine_access::STALE_AFTER);
    }
}
