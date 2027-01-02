use chrono::NaiveDateTime;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReapReason {
    /// Allocated but never sent a heartbeat within the boot grace window (crash/legacy/id-bug).
    NeverReported,
    /// Reported 0 players for longer than its per-map empty timeout (+ buffer).
    Empty,
    /// Still claims players but its heartbeat went silent past the stale window — crashed while
    /// populated (e.g. SIGSEGV-on-login), so its positive count is a lie and join_map would
    /// route new players onto a corpse.
    Stale,
}

/// Inputs to [`reap_decision`]. A named struct rather than a 14-arg positional call: the original
/// signature packed several adjacent `i64`/`bool`/`Option<NaiveDateTime>` params (`stale_secs`,
/// `min_empty_secs`, `allow_never_reported`, `empty_fresh_secs`, `is_draining`, `drain_deadline`),
/// any two of which could be silently transposed at a call site with no type error. All fields are
/// `Copy`, so `reap_decision` destructures by value and the policy body is unchanged.
#[derive(Debug, Clone, Copy)]
pub struct ReapInputs {
    pub player_count: i32,
    pub last_update_from_server: Option<NaiveDateTime>,
    pub last_server_empty_date: Option<NaiveDateTime>,
    pub create_date: Option<NaiveDateTime>,
    pub minutes_to_shutdown_after_empty: i32,
    pub boot_grace_secs: i64,
    pub empty_buffer_secs: i64,
    pub stale_secs: i64,
    pub min_empty_secs: i64,
    pub allow_never_reported: bool,
    pub empty_fresh_secs: i64,
    pub is_draining: bool,
    pub drain_deadline: Option<NaiveDateTime>,
    pub now: NaiveDateTime,
}

/// Pure policy: should this instance be torn down, and why?
/// `None` = keep. The server's own `SDK.Shutdown()` is the primary path; this is the backstop.
///
/// The drain deadline wins over everything, players included. Until then a draining server is left
/// to stop itself, unless its heartbeat is lost.
///
/// An empty marker counts only with a recent heartbeat: a wedged server reports a frozen 0 while
/// players are on it. `stale_secs` and never-reported reaping stay off until heartbeats are known
/// to work, because without them every live server looks dead.
pub fn reap_decision(i: &ReapInputs) -> Option<ReapReason> {
    let &ReapInputs {
        player_count,
        last_update_from_server,
        last_server_empty_date,
        create_date,
        minutes_to_shutdown_after_empty,
        boot_grace_secs,
        empty_buffer_secs,
        stale_secs,
        min_empty_secs,
        allow_never_reported,
        empty_fresh_secs,
        is_draining,
        drain_deadline,
        now,
    } = i;

    if is_draining {
        if let Some(deadline) = drain_deadline {
            if now > deadline {
                return Some(ReapReason::Stale);
            }
        }
    }

    if player_count > 0 {
        if stale_secs > 0 {
            if let Some(last) = last_update_from_server {
                if (now - last).num_seconds() > stale_secs {
                    return Some(ReapReason::Stale);
                }
            }
        }
        return None;
    }

    if is_draining {
        if empty_fresh_secs > 0 {
            match last_update_from_server {
                Some(last) if (now - last).num_seconds() <= empty_fresh_secs => {}
                Some(_) => return Some(ReapReason::Stale),
                None => {
                    if let Some(created) = create_date {
                        if (now - created).num_seconds() > boot_grace_secs {
                            return Some(ReapReason::Stale);
                        }
                    }
                }
            }
        }
        return None;
    }

    if last_update_from_server.is_none() {
        if allow_never_reported {
            if let Some(created) = create_date {
                if (now - created).num_seconds() > boot_grace_secs {
                    return Some(ReapReason::NeverReported);
                }
            }
        }
        return None;
    }

    if let Some(empty_since) = last_server_empty_date {
        if empty_fresh_secs > 0 {
            let fresh = matches!(
                last_update_from_server,
                Some(last) if (now - last).num_seconds() <= empty_fresh_secs
            );
            if !fresh {
                return None;
            }
        }
        let limit = ((minutes_to_shutdown_after_empty.max(0) as i64) * 60 + empty_buffer_secs)
            .max(min_empty_secs);
        if (now - empty_since).num_seconds() > limit {
            return Some(ReapReason::Empty);
        }
    }
    None
}

/// True when an empty (0-player, empty-marker-set) instance is being RETAINED *purely* because its
/// heartbeat is stale relative to `empty_fresh_secs` — i.e. the freshness gate is the only thing
/// blocking its Empty reap. The caller sums this per cycle and logs it so a misconfigured
/// `empty_fresh_secs < heartbeat_interval` (which makes the Empty reap silently never fire) shows up
/// instead of looking like "nothing to reap". A NULL `last_update` is the never-reported path, not
/// this gate.
pub fn retained_due_to_stale_heartbeat(
    player_count: i32,
    last_update_from_server: Option<NaiveDateTime>,
    last_server_empty_date: Option<NaiveDateTime>,
    empty_fresh_secs: i64,
    now: NaiveDateTime,
) -> bool {
    if player_count != 0 || empty_fresh_secs <= 0 || last_server_empty_date.is_none() {
        return false;
    }
    match last_update_from_server {
        Some(last) => (now - last).num_seconds() > empty_fresh_secs,
        None => false,
    }
}

/// Splits a batch of reap "misses" — candidates the in-memory `zone_servers` map couldn't name —
/// against the GameServer names resolved from the DB, into:
///   - `targets`: `(instance_id, gs_name, reason)` ready for deallocate-first teardown.
///   - `unresolved`: `(instance_id, reason)` with no resolvable name (NULL column, or a row the DB
///     batch didn't return) — nothing to deallocate, so the caller takes the terminal `status=0`
///     path with a one-time warn.
///
/// Pure (no DB/Agones) so the miss-resolution + terminal-state branch is unit-testable; the caller
/// owns IO (the DB batch lookup feeding `resolved`, and the teardown/status flip on the results).
/// A DB error must NOT reach here as an empty `resolved` map — that would misclassify every miss as
/// unresolved and mass-flip live rows to `status=0`; the caller skips this call entirely on error.
#[allow(clippy::type_complexity)]
pub fn resolve_misses(
    misses: Vec<(i32, ReapReason)>,
    resolved: &HashMap<i32, Option<String>>,
) -> (Vec<(i32, String, ReapReason)>, Vec<(i32, ReapReason)>) {
    let mut targets = Vec::new();
    let mut unresolved = Vec::new();
    for (id, reason) in misses {
        match resolved.get(&id).cloned().flatten() {
            Some(gs) => targets.push((id, gs, reason)),
            None => unresolved.push((id, reason)),
        }
    }
    (targets, unresolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").unwrap()
    }

    /// Neutral baseline: 0 players, no heartbeat/empty marker, gates off, not draining. Each test
    /// overrides only the fields it exercises via `..base(now)`, so a test reads as the delta from
    /// "nothing reapable" — and there are no positional args to transpose.
    fn base(now: NaiveDateTime) -> ReapInputs {
        ReapInputs {
            player_count: 0,
            last_update_from_server: None,
            last_server_empty_date: None,
            create_date: None,
            minutes_to_shutdown_after_empty: 1,
            boot_grace_secs: 600,
            empty_buffer_secs: 30,
            stale_secs: 0,
            min_empty_secs: 0,
            allow_never_reported: false,
            empty_fresh_secs: 0,
            is_draining: false,
            drain_deadline: None,
            now,
        }
    }

    #[test]
    fn never_reported_past_grace_is_reaped_when_allowed() {
        let now = ts("2026-06-23 12:00:00");
        let created = ts("2026-06-23 11:40:00");
        let d = reap_decision(&ReapInputs {
            create_date: Some(created),
            allow_never_reported: true,
            ..base(now)
        });
        assert_eq!(d, Some(ReapReason::NeverReported));
    }

    #[test]
    fn never_reported_is_kept_when_gated_off() {
        let now = ts("2026-06-23 12:00:00");
        let created = ts("2026-06-23 11:40:00");
        let d = reap_decision(&ReapInputs {
            create_date: Some(created),
            ..base(now)
        });
        assert_eq!(d, None);
    }

    #[test]
    fn never_reported_within_grace_is_kept() {
        let now = ts("2026-06-23 12:00:00");
        let created = ts("2026-06-23 11:55:00");
        let d = reap_decision(&ReapInputs {
            last_server_empty_date: Some(ts("2026-06-23 11:55:00")),
            create_date: Some(created),
            allow_never_reported: true,
            ..base(now)
        });
        assert_eq!(d, None);
    }

    #[test]
    fn empty_past_timeout_is_reaped() {
        let now = ts("2026-06-23 12:00:00");
        let empty_since = ts("2026-06-23 11:58:00");
        let d = reap_decision(&ReapInputs {
            last_update_from_server: Some(now),
            last_server_empty_date: Some(empty_since),
            create_date: Some(ts("2026-06-23 10:00:00")),
            ..base(now)
        });
        assert_eq!(d, Some(ReapReason::Empty));
    }

    #[test]
    fn empty_within_timeout_is_kept() {
        let now = ts("2026-06-23 12:00:00");
        let empty_since = ts("2026-06-23 11:59:30");
        let d = reap_decision(&ReapInputs {
            last_update_from_server: Some(now),
            last_server_empty_date: Some(empty_since),
            create_date: Some(ts("2026-06-23 10:00:00")),
            ..base(now)
        });
        assert_eq!(d, None);
    }

    #[test]
    fn populated_is_never_reaped() {
        let now = ts("2026-06-23 12:00:00");
        let d = reap_decision(&ReapInputs {
            player_count: 5,
            last_update_from_server: Some(now),
            create_date: Some(ts("2026-06-23 10:00:00")),
            allow_never_reported: true,
            ..base(now)
        });
        assert_eq!(d, None);
    }

    #[test]
    fn zero_players_without_empty_marker_is_kept() {
        let now = ts("2026-06-23 12:00:00");
        let d = reap_decision(&ReapInputs {
            last_update_from_server: Some(now),
            create_date: Some(ts("2026-06-23 10:00:00")),
            allow_never_reported: true,
            ..base(now)
        });
        assert_eq!(d, None);
    }

    #[test]
    fn stale_populated_is_reaped_when_enabled() {
        let now = ts("2026-06-23 12:00:00");
        let last = ts("2026-06-23 11:56:40");
        let d = reap_decision(&ReapInputs {
            player_count: 5,
            last_update_from_server: Some(last),
            create_date: Some(ts("2026-06-23 10:00:00")),
            stale_secs: 120,
            ..base(now)
        });
        assert_eq!(d, Some(ReapReason::Stale));
    }

    #[test]
    fn stale_populated_is_kept_when_disabled() {
        let now = ts("2026-06-23 12:00:00");
        let last = ts("2026-06-23 11:56:40");
        let d = reap_decision(&ReapInputs {
            player_count: 5,
            last_update_from_server: Some(last),
            create_date: Some(ts("2026-06-23 10:00:00")),
            ..base(now)
        });
        assert_eq!(d, None);
    }

    #[test]
    fn populated_with_recent_heartbeat_is_kept() {
        let now = ts("2026-06-23 12:00:00");
        let last = ts("2026-06-23 11:59:00");
        let d = reap_decision(&ReapInputs {
            player_count: 5,
            last_update_from_server: Some(last),
            create_date: Some(ts("2026-06-23 10:00:00")),
            stale_secs: 120,
            ..base(now)
        });
        assert_eq!(d, None);
    }

    #[test]
    fn empty_within_floor_is_kept() {
        let now = ts("2026-06-23 12:00:00");
        let empty_since = ts("2026-06-23 11:58:00");
        let d = reap_decision(&ReapInputs {
            last_update_from_server: Some(now),
            last_server_empty_date: Some(empty_since),
            create_date: Some(ts("2026-06-23 10:00:00")),
            min_empty_secs: 300,
            ..base(now)
        });
        assert_eq!(d, None);
    }

    #[test]
    fn empty_past_floor_is_reaped() {
        let now = ts("2026-06-23 12:00:00");
        let empty_since = ts("2026-06-23 11:53:20");
        let d = reap_decision(&ReapInputs {
            last_update_from_server: Some(now),
            last_server_empty_date: Some(empty_since),
            create_date: Some(ts("2026-06-23 10:00:00")),
            min_empty_secs: 300,
            ..base(now)
        });
        assert_eq!(d, Some(ReapReason::Empty));
    }

    #[test]
    fn empty_with_stale_heartbeat_is_kept() {
        let now = ts("2026-06-23 12:00:00");
        let last = ts("2026-06-23 11:55:00");
        let empty_since = ts("2026-06-23 11:50:00");
        let d = reap_decision(&ReapInputs {
            last_update_from_server: Some(last),
            last_server_empty_date: Some(empty_since),
            create_date: Some(ts("2026-06-23 10:00:00")),
            empty_fresh_secs: 120,
            ..base(now)
        });
        assert_eq!(d, None);
    }

    #[test]
    fn empty_with_fresh_heartbeat_is_reaped() {
        let now = ts("2026-06-23 12:00:00");
        let last = ts("2026-06-23 11:59:30");
        let empty_since = ts("2026-06-23 11:58:00");
        let d = reap_decision(&ReapInputs {
            last_update_from_server: Some(last),
            last_server_empty_date: Some(empty_since),
            create_date: Some(ts("2026-06-23 10:00:00")),
            empty_fresh_secs: 120,
            ..base(now)
        });
        assert_eq!(d, Some(ReapReason::Empty));
    }

    #[test]
    fn draining_empty_fresh_is_exempt() {
        let now = ts("2026-06-23 12:00:00");
        let last = ts("2026-06-23 11:59:00");
        let empty_since = ts("2026-06-23 11:58:00");
        let d = reap_decision(&ReapInputs {
            last_update_from_server: Some(last),
            last_server_empty_date: Some(empty_since),
            create_date: Some(ts("2026-06-23 10:00:00")),
            empty_fresh_secs: 180,
            is_draining: true,
            ..base(now)
        });
        assert_eq!(d, None);
    }

    #[test]
    fn draining_empty_stale_heartbeat_is_reaped() {
        let now = ts("2026-06-23 12:00:00");
        let last = ts("2026-06-23 11:55:00");
        let empty_since = ts("2026-06-23 11:58:00");
        let d = reap_decision(&ReapInputs {
            last_update_from_server: Some(last),
            last_server_empty_date: Some(empty_since),
            create_date: Some(ts("2026-06-23 10:00:00")),
            empty_fresh_secs: 180,
            is_draining: true,
            ..base(now)
        });
        assert_eq!(d, Some(ReapReason::Stale));
    }

    #[test]
    fn draining_past_deadline_is_reaped() {
        let now = ts("2026-06-23 12:00:00");
        let last = ts("2026-06-23 11:59:30");
        let deadline = ts("2026-06-23 11:59:00");
        let d = reap_decision(&ReapInputs {
            last_update_from_server: Some(last),
            create_date: Some(ts("2026-06-23 10:00:00")),
            empty_fresh_secs: 180,
            is_draining: true,
            drain_deadline: Some(deadline),
            ..base(now)
        });
        assert_eq!(d, Some(ReapReason::Stale));
    }

    #[test]
    fn draining_populated_past_deadline_is_reaped() {
        let now = ts("2026-06-23 12:00:00");
        let last = ts("2026-06-23 11:59:30");
        let deadline = ts("2026-06-23 11:59:00");
        let d = reap_decision(&ReapInputs {
            player_count: 5,
            last_update_from_server: Some(last),
            create_date: Some(ts("2026-06-23 10:00:00")),
            stale_secs: 120,
            empty_fresh_secs: 180,
            is_draining: true,
            drain_deadline: Some(deadline),
            ..base(now)
        });
        assert_eq!(d, Some(ReapReason::Stale));
    }

    #[test]
    fn draining_populated_before_deadline_is_kept() {
        let now = ts("2026-06-23 12:00:00");
        let last = ts("2026-06-23 11:59:30");
        let deadline = ts("2026-06-23 12:05:00");
        let d = reap_decision(&ReapInputs {
            player_count: 5,
            last_update_from_server: Some(last),
            create_date: Some(ts("2026-06-23 10:00:00")),
            stale_secs: 120,
            empty_fresh_secs: 180,
            is_draining: true,
            drain_deadline: Some(deadline),
            ..base(now)
        });
        assert_eq!(d, None);
    }

    #[test]
    fn draining_exempt_when_liveness_gate_off() {
        let now = ts("2026-06-23 12:00:00");
        let empty_since = ts("2026-06-23 11:58:00");
        let d = reap_decision(&ReapInputs {
            last_update_from_server: Some(now),
            last_server_empty_date: Some(empty_since),
            create_date: Some(ts("2026-06-23 10:00:00")),
            is_draining: true,
            ..base(now)
        });
        assert_eq!(d, None);
    }

    #[test]
    fn draining_populated_stale_is_reaped() {
        let now = ts("2026-06-23 12:00:00");
        let last = ts("2026-06-23 11:56:40");
        let d = reap_decision(&ReapInputs {
            player_count: 5,
            last_update_from_server: Some(last),
            create_date: Some(ts("2026-06-23 10:00:00")),
            stale_secs: 120,
            is_draining: true,
            ..base(now)
        });
        assert_eq!(d, Some(ReapReason::Stale));
    }

    #[test]
    fn draining_never_reported_within_boot_grace_is_kept() {
        let now = ts("2026-06-23 12:00:00");
        let created = ts("2026-06-23 11:58:00");
        let d = reap_decision(&ReapInputs {
            create_date: Some(created),
            empty_fresh_secs: 180,
            is_draining: true,
            ..base(now)
        });
        assert_eq!(d, None);
    }

    #[test]
    fn draining_never_reported_past_boot_grace_is_reaped() {
        let now = ts("2026-06-23 12:00:00");
        let created = ts("2026-06-23 11:40:00");
        let d = reap_decision(&ReapInputs {
            create_date: Some(created),
            empty_fresh_secs: 180,
            is_draining: true,
            ..base(now)
        });
        assert_eq!(d, Some(ReapReason::Stale));
    }

    #[test]
    fn not_draining_empty_still_reaped() {
        let now = ts("2026-06-23 12:00:00");
        let last = ts("2026-06-23 11:59:30");
        let empty_since = ts("2026-06-23 11:58:00");
        let d = reap_decision(&ReapInputs {
            last_update_from_server: Some(last),
            last_server_empty_date: Some(empty_since),
            create_date: Some(ts("2026-06-23 10:00:00")),
            empty_fresh_secs: 180,
            ..base(now)
        });
        assert_eq!(d, Some(ReapReason::Empty));
    }

    #[test]
    fn resolve_misses_named_becomes_target() {
        let resolved = HashMap::from([(1, Some("gs-alpha".to_string()))]);
        let (targets, unresolved) = resolve_misses(vec![(1, ReapReason::Empty)], &resolved);
        assert_eq!(
            targets,
            vec![(1, "gs-alpha".to_string(), ReapReason::Empty)]
        );
        assert!(unresolved.is_empty());
    }

    #[test]
    fn resolve_misses_null_name_is_unresolved() {
        let resolved = HashMap::from([(2, None)]);
        let (targets, unresolved) = resolve_misses(vec![(2, ReapReason::NeverReported)], &resolved);
        assert!(targets.is_empty());
        assert_eq!(unresolved, vec![(2, ReapReason::NeverReported)]);
    }

    #[test]
    fn resolve_misses_absent_row_is_unresolved() {
        let resolved = HashMap::new();
        let (targets, unresolved) = resolve_misses(vec![(3, ReapReason::Stale)], &resolved);
        assert!(targets.is_empty());
        assert_eq!(unresolved, vec![(3, ReapReason::Stale)]);
    }

    #[test]
    fn resolve_misses_mixed_batch_partitions() {
        let resolved = HashMap::from([
            (1, Some("gs-a".to_string())),
            (2, None),
            (4, Some("gs-d".to_string())),
        ]);
        let misses = vec![
            (1, ReapReason::Empty),
            (2, ReapReason::Empty),
            (3, ReapReason::NeverReported),
            (4, ReapReason::Stale),
        ];
        let (targets, unresolved) = resolve_misses(misses, &resolved);
        assert_eq!(
            targets,
            vec![
                (1, "gs-a".to_string(), ReapReason::Empty),
                (4, "gs-d".to_string(), ReapReason::Stale),
            ]
        );
        assert_eq!(
            unresolved,
            vec![(2, ReapReason::Empty), (3, ReapReason::NeverReported)]
        );
    }

    #[test]
    fn retained_stale_empty_is_flagged() {
        let now = ts("2026-06-23 12:00:00");
        let last = ts("2026-06-23 11:55:00");
        let empty = ts("2026-06-23 11:50:00");
        assert!(retained_due_to_stale_heartbeat(
            0,
            Some(last),
            Some(empty),
            120,
            now
        ));
    }

    #[test]
    fn retained_fresh_empty_is_not_flagged() {
        let now = ts("2026-06-23 12:00:00");
        let last = ts("2026-06-23 11:59:30");
        let empty = ts("2026-06-23 11:50:00");
        assert!(!retained_due_to_stale_heartbeat(
            0,
            Some(last),
            Some(empty),
            120,
            now
        ));
    }

    #[test]
    fn retained_never_reported_is_not_flagged() {
        let now = ts("2026-06-23 12:00:00");
        let empty = ts("2026-06-23 11:50:00");
        assert!(!retained_due_to_stale_heartbeat(
            0,
            None,
            Some(empty),
            120,
            now
        ));
    }

    #[test]
    fn retained_gate_off_or_populated_or_no_marker_not_flagged() {
        let now = ts("2026-06-23 12:00:00");
        let last = ts("2026-06-23 11:55:00");
        let empty = ts("2026-06-23 11:50:00");
        assert!(!retained_due_to_stale_heartbeat(
            0,
            Some(last),
            Some(empty),
            0,
            now
        ));
        assert!(!retained_due_to_stale_heartbeat(
            3,
            Some(last),
            Some(empty),
            120,
            now
        ));
        assert!(!retained_due_to_stale_heartbeat(
            0,
            Some(last),
            None,
            120,
            now
        ));
    }
}
