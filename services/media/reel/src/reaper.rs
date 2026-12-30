use crate::state;

pub fn is_reapable(m: &state::Metadata) -> bool {
    use state::TorrentState;
    if m.state == TorrentState::Leeching {
        return false;
    }
    // The record is all that says the credits are owed back.
    if crate::billing::pending_refund(m).is_some() {
        return false;
    }
    true
}

pub fn is_expired(m: &state::Metadata, ttl_secs: u64, now: u64) -> bool {
    now.saturating_sub(m.last_access) > ttl_secs && is_reapable(m)
}

pub fn select_expired(items: &[state::Metadata], ttl_secs: u64, now: u64) -> Vec<String> {
    items
        .iter()
        .filter(|m| is_expired(m, ttl_secs, now))
        .map(|m| m.id.clone())
        .collect()
}

use crate::util::now_secs;

pub async fn reap_loop(
    engine: crate::engine::Engine,
    player: crate::play::Player,
    ttl_secs: u64,
    interval_secs: u64,
) {
    let mut ticker = tokio::time::interval(std::time::Duration::from_secs(interval_secs.max(1)));
    loop {
        ticker.tick().await;
        let now = now_secs();
        for id in engine.expired(ttl_secs, now) {
            if engine.reap(&id, ttl_secs, now).await {
                player.forget(&id);
            }
        }
        let sweeper = engine.clone();
        let swept = tokio::task::spawn_blocking(move || sweeper.sweep_orphans(ttl_secs, now))
            .await
            .unwrap_or(0);
        if swept > 0 {
            tracing::info!(count = swept, "swept orphaned files not tracked in state");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Metadata, TorrentState};

    fn meta(id: &str, last_access: u64) -> Metadata {
        Metadata {
            id: id.into(),
            name: id.into(),
            path: format!("/lib/{id}"),
            size: 1,
            completed_at: Some(last_access),
            last_access,
            state: TorrentState::Seeding,
            error: None,
            active_path: None,
            added_at: 0,
            account_id: None,
            billed_credits: None,
            billed_at: None,
            refunded_at: None,
            billing_error: None,
        }
    }

    #[test]
    fn select_expired_uses_ttl_boundary() {
        let items = vec![meta("old", 0), meta("fresh", 100)];
        let expired = select_expired(&items, 50, 120);
        assert_eq!(expired, vec!["old".to_string()]);
    }

    #[test]
    fn leeching_is_not_reapable() {
        let mut m = meta("d", 0);
        m.state = TorrentState::Leeching;
        assert!(!is_reapable(&m));
    }

    #[test]
    fn an_unrefunded_failure_is_not_reapable() {
        let mut m = meta("f", 0);
        m.state = TorrentState::Failed;
        m.account_id = Some("acct-1".into());
        m.billed_credits = Some(4);
        m.billed_at = Some(1);
        assert!(!is_reapable(&m));
        m.refunded_at = Some(2);
        assert!(is_reapable(&m));
    }

    #[test]
    fn select_expired_skips_active_download() {
        let mut leech = meta("dl", 0);
        leech.state = TorrentState::Leeching;
        let items = vec![leech, meta("done", 0)];
        let expired = select_expired(&items, 50, 120);
        assert_eq!(expired, vec!["done".to_string()]);
    }
}
