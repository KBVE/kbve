//! Queries in ClickHouse key on `event`, never on the message.

pub fn torrent_added(id: &str, scheme: &str) {
    tracing::info!(event = "torrent_added", id, scheme, "torrent added");
}

pub fn torrent_completed(id: &str, size: u64) {
    tracing::info!(
        event = "torrent_completed",
        id,
        size,
        "torrent moved to library"
    );
}

pub fn torrent_failed(id: &str, phase: &str, reason: &str) {
    tracing::warn!(
        event = "torrent_failed",
        id,
        phase,
        reason,
        "torrent failed"
    );
}

pub fn torrent_stall_recovery(id: &str, attempt: u32) {
    tracing::warn!(
        event = "torrent_stall_recovery",
        id,
        attempt,
        "leech stalled; redialing swarm"
    );
}

pub fn reaped(id: &str, name: &str, size: u64) {
    tracing::info!(event = "reaped", id, name, size, "reaped");
}

pub fn swept(path: &str) {
    tracing::info!(event = "swept", path, "orphan file removed by sweeper");
}

pub fn reconcile_failed(id: &str, name: &str) {
    tracing::warn!(
        event = "reconcile_failed",
        id,
        name,
        "leeching torrent failed on restart (no session persistence)"
    );
}

pub fn stream_served(id: &str, bytes: u64, delivery: &str, partial: bool) {
    tracing::info!(
        event = "stream_served",
        id,
        bytes,
        delivery,
        partial,
        "stream served"
    );
}

pub fn download_served(id: &str, file: &str, bytes: u64, partial: bool) {
    tracing::info!(
        event = "download_served",
        id,
        file,
        bytes,
        partial,
        "file download served"
    );
}

pub fn archive_served(id: &str, files: usize) {
    tracing::info!(
        event = "archive_served",
        id,
        files,
        "zip archive stream started"
    );
}

pub fn fetch_billed(id: &str, credits: u64) {
    tracing::info!(
        event = "fetch_billed",
        id,
        credits,
        "fetch charged to wallet"
    );
}

pub fn fetch_refunded(id: &str) {
    tracing::info!(event = "fetch_refunded", id, "failed fetch refunded");
}

pub fn vpn_leak(route: &str) {
    tracing::error!(
        event = "vpn_leak",
        route,
        "vpn egress check failed; pausing all torrents (possible ip leak)"
    );
}

pub fn vpn_restored() {
    tracing::info!(
        event = "vpn_restored",
        "vpn egress restored; resuming torrents"
    );
}
