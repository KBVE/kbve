//! `POST /reports`: a player or a host reported from the game or the site.
//! Each accepted report is logged under [`TARGET`] for review; a reviewed ban
//! goes in the denylist [`crate::lobbies::Board`] reads.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use bevy::log::info;
use serde::Deserialize;

use crate::identity::PlayerKey;
use crate::lobbies::Refused;

/// The log target reviewers filter on.
pub const TARGET: &str = "rareicon::report";

/// One report a reporter per player in this window: a second is refused, not
/// counted twice.
const AGAIN_WITHIN: Duration = Duration::from_secs(24 * 60 * 60);

/// Reports a reporter may file in [`MOST_WITHIN`], about anybody.
const MOST: usize = 5;
const MOST_WITHIN: Duration = Duration::from_secs(60 * 60);

/// Bounds memory against a flood of reporters.
const MOST_REPORTERS: usize = 10_000;

const STEAMID_DIGITS: usize = 17;

/// Universe public, type individual, instance desktop: the high half of every
/// player's SteamID64.
const INDIVIDUAL: u64 = 0x0110_0001;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reporter {
    Steam(u64),
    Account(PlayerKey),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Cheating,
    Harassment,
    Griefing,
    Name,
    Other,
}

/// Ids as strings, as the site's list gives them.
#[derive(Deserialize)]
struct Said {
    target_steamid: String,
    #[serde(default)]
    lobby_id: Option<String>,
    reason: Reason,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Report {
    pub reporter: Reporter,
    pub target: u64,
    pub lobby: Option<u64>,
    pub reason: Reason,
}

#[derive(Default)]
pub struct Desk {
    /// Each reporter's reports within [`AGAIN_WITHIN`], in no set order:
    /// reporters are vouched for concurrently, so they arrive out of order.
    filed: Mutex<HashMap<Reporter, Vec<(Instant, u64)>>>,
}

impl Desk {
    pub fn take(&self, reporter: Reporter, body: &[u8], now: Instant) -> Result<Report, Refused> {
        let said: Said = serde_json::from_slice(body).map_err(|_| Refused::Malformed)?;
        let target = steamid(&said.target_steamid).ok_or(Refused::Malformed)?;
        let lobby = match said.lobby_id.as_deref() {
            None => None,
            Some(lobby) => Some(
                lobby
                    .parse::<u64>()
                    .ok()
                    .filter(|lobby| *lobby != 0)
                    .ok_or(Refused::Malformed)?,
            ),
        };
        if reporter == Reporter::Steam(target) {
            return Err(Refused::Malformed);
        }

        let mut filed = self.filed.lock().unwrap_or_else(PoisonError::into_inner);
        let current = |(at, _): &(Instant, u64)| now.saturating_duration_since(*at) < AGAIN_WITHIN;
        filed.retain(|_, times| times.iter().any(current));
        if filed.len() >= MOST_REPORTERS && !filed.contains_key(&reporter) {
            return Err(Refused::Full);
        }
        let mine = filed.entry(reporter).or_default();
        mine.retain(current);
        let lately = mine
            .iter()
            .filter(|(at, _)| now.saturating_duration_since(*at) < MOST_WITHIN)
            .count();
        if lately >= MOST || mine.iter().any(|(_, already)| *already == target) {
            return Err(Refused::TooOften);
        }
        mine.push((now, target));
        drop(filed);

        let report = Report {
            reporter,
            target,
            lobby,
            reason: said.reason,
        };
        info!(
            target: TARGET,
            reporter = %said_by(reporter),
            target_steamid = target,
            lobby_id = lobby,
            reason = ?report.reason,
            "player reported"
        );
        Ok(report)
    }
}

fn said_by(reporter: Reporter) -> String {
    match reporter {
        Reporter::Steam(steamid) => format!("steam:{steamid}"),
        Reporter::Account(key) => format!(
            "account:{}",
            key.iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        ),
    }
}

fn steamid(said: &str) -> Option<u64> {
    (said.len() == STEAMID_DIGITS && said.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| said.parse().ok())
        .flatten()
        .filter(|id: &u64| id >> 32 == INDIVIDUAL && id & 0xffff_ffff != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALICE: u64 = 76_561_197_960_287_930;
    const BOB: u64 = 76_561_197_960_287_931;
    const LOBBY: u64 = 109_775_241_000_000_001;

    fn about(target: u64, reason: &str) -> Vec<u8> {
        serde_json::json!({
            "target_steamid": target.to_string(),
            "lobby_id": LOBBY.to_string(),
            "reason": reason,
        })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn a_report_is_accepted_once_per_window() {
        let desk = Desk::default();
        let now = Instant::now();
        let alice = Reporter::Steam(ALICE);

        assert_eq!(
            desk.take(alice, &about(BOB, "cheating"), now),
            Ok(Report {
                reporter: alice,
                target: BOB,
                lobby: Some(LOBBY),
                reason: Reason::Cheating,
            })
        );
        assert_eq!(
            desk.take(alice, &about(BOB, "harassment"), now + MOST_WITHIN),
            Err(Refused::TooOften),
            "another reason is still the same player"
        );
        assert!(
            desk.take(alice, &about(BOB, "cheating"), now + AGAIN_WITHIN)
                .is_ok()
        );
    }

    #[test]
    fn reports_taken_out_of_order_each_keep_their_own_day() {
        let desk = Desk::default();
        let now = Instant::now();
        let alice = Reporter::Steam(ALICE);
        let carol = BOB + 1;

        assert!(
            desk.take(alice, &about(BOB, "other"), now + Duration::from_secs(1))
                .is_ok()
        );
        assert!(desk.take(alice, &about(carol, "other"), now).is_ok());
        assert_eq!(
            desk.take(alice, &about(BOB, "other"), now + AGAIN_WITHIN),
            Err(Refused::TooOften),
            "the later report is still inside its day"
        );
        assert!(
            desk.take(alice, &about(carol, "other"), now + AGAIN_WITHIN)
                .is_ok()
        );
    }

    #[test]
    fn two_reporters_each_report_the_same_player() {
        let desk = Desk::default();
        let now = Instant::now();

        assert!(
            desk.take(Reporter::Steam(ALICE), &about(BOB, "name"), now)
                .is_ok()
        );
        assert!(
            desk.take(Reporter::Account([7; 16]), &about(BOB, "name"), now)
                .is_ok()
        );
    }

    #[test]
    fn a_reporter_files_only_so_many_an_hour() {
        let desk = Desk::default();
        let now = Instant::now();
        let alice = Reporter::Steam(ALICE);

        for n in 0..MOST as u64 {
            assert!(desk.take(alice, &about(BOB + 1 + n, "other"), now).is_ok());
        }
        let next = about(BOB, "other");
        assert_eq!(desk.take(alice, &next, now), Err(Refused::TooOften));
        assert!(desk.take(alice, &next, now + MOST_WITHIN).is_ok());
    }

    #[test]
    fn nobody_reports_themselves_or_a_malformed_player() {
        let desk = Desk::default();
        let now = Instant::now();
        let alice = Reporter::Steam(ALICE);

        assert_eq!(
            desk.take(alice, &about(ALICE, "other"), now),
            Err(Refused::Malformed)
        );
        for body in [
            serde_json::json!({ "target_steamid": "123", "reason": "other" }),
            serde_json::json!({ "target_steamid": "00000000000000000", "reason": "other" }),
            serde_json::json!({ "target_steamid": "76561197960265728", "reason": "other" }),
            serde_json::json!({ "target_steamid": "90071992547409920", "reason": "other" }),
            serde_json::json!({ "target_steamid": BOB, "reason": "other" }),
            serde_json::json!({ "target_steamid": BOB.to_string(), "reason": "spite" }),
            serde_json::json!({ "target_steamid": BOB.to_string(), "reason": "other", "lobby_id": "0" }),
            serde_json::json!({ "target_steamid": BOB.to_string() }),
        ] {
            assert_eq!(
                desk.take(alice, body.to_string().as_bytes(), now),
                Err(Refused::Malformed),
                "{body}"
            );
        }
        assert!(
            desk.take(
                alice,
                serde_json::json!({ "target_steamid": BOB.to_string(), "reason": "griefing" })
                    .to_string()
                    .as_bytes(),
                now
            )
            .is_ok(),
            "a lobby is not needed to report a player"
        );
    }
}
