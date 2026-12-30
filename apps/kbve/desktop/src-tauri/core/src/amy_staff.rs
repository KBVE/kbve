//! Who besides the owner Amy hears in Discord: KBVE staff, looked up by Discord id and remembered
//! for a while. A failed lookup counts as not staff.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use crate::auth::Access;
use serde::Serialize;

const STAFF_FOR: Duration = Duration::from_secs(600);
/// Asked again from here on, so a refresh lands before the answer lapses mid-conversation.
const REFRESH_AFTER: Duration = Duration::from_secs(420);
const NOT_STAFF_FOR: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Unheard {
    StaffOff,
    NotStaff,
    /// Whether they are staff could not be read.
    Unchecked,
}

struct Known {
    /// Their name when they are staff.
    staff: Result<String, Unheard>,
    at: Instant,
}

#[derive(Default)]
struct Roll {
    known: HashMap<String, Known>,
    asking: std::collections::HashSet<String>,
    /// Bumped by `forget`, so a lookup begun before it teaches nothing.
    round: u64,
}

static ENABLED: AtomicBool = AtomicBool::new(false);
static ROLL: LazyLock<Mutex<Roll>> = LazyLock::new(Default::default);

impl Roll {
    fn staff_name(&self, id: &str, now: Instant) -> Option<String> {
        let k = self.known.get(id)?;
        (now.duration_since(k.at) < STAFF_FOR)
            .then(|| k.staff.clone().ok())
            .flatten()
    }

    fn unheard(&self, id: &str) -> Option<Unheard> {
        self.known.get(id)?.staff.as_ref().err().copied()
    }

    fn should_ask(&self, id: &str, now: Instant) -> bool {
        let snowflake = (17..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit());
        snowflake
            && !self.asking.contains(id)
            && self.known.get(id).is_none_or(|k| {
                let keep = if k.staff.is_ok() {
                    REFRESH_AFTER
                } else {
                    NOT_STAFF_FOR
                };
                now.duration_since(k.at) >= keep
            })
    }

    fn learn(&mut self, id: &str, round: u64, staff: Result<String, Unheard>, now: Instant) {
        if round == self.round {
            self.asking.remove(id);
            self.known.insert(id.to_string(), Known { staff, at: now });
        }
    }

    fn forget(&mut self) {
        self.known.clear();
        self.asking.clear();
        self.round += 1;
    }
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::SeqCst);
    forget();
}

pub fn forget() {
    ROLL.lock().unwrap().forget();
}

/// The staff member's name, when staff are heard and this Discord user is known to be one.
pub fn name_of(discord_id: &str) -> Option<String> {
    if !ENABLED.load(Ordering::SeqCst) {
        return None;
    }
    ROLL.lock().unwrap().staff_name(discord_id, Instant::now())
}

/// What [`look_up`] can say of a speaker.
pub enum Lookup<F> {
    /// Why they are not heard, if they are not.
    Known(Option<Unheard>),
    /// kbve.com must be asked first; the answer says the same.
    Asking(F),
}

/// Looks up a speaker, with kbve.com asked about one not yet known. `access` is read only while staff are heard.
pub fn look_up(
    access: impl FnOnce() -> Access,
    discord_id: &str,
) -> Lookup<impl std::future::Future<Output = Option<Unheard>> + Send + 'static> {
    if !ENABLED.load(Ordering::SeqCst) {
        return Lookup::Known(Some(Unheard::StaffOff));
    }
    let token = match access() {
        Access::Held { token, .. } => Some(token),
        Access::SignedOut => None,
        // Nothing is learned from it, so the speaker is asked about again once a token is usable.
        Access::Waiting => {
            let unheard = name_of(discord_id).is_none();
            return Lookup::Known(unheard.then_some(Unheard::Unchecked));
        }
    };
    let round = {
        let mut roll = ROLL.lock().unwrap();
        if !roll.should_ask(discord_id, Instant::now()) {
            return Lookup::Known(roll.unheard(discord_id));
        }
        roll.asking.insert(discord_id.to_string());
        roll.round
    };
    let id = discord_id.to_string();
    Lookup::Asking(async move {
        let staff = match token {
            Some(token) => match ask(&id, &token).await {
                Ok(staff) => staff.ok_or(Unheard::NotStaff),
                Err(e) => {
                    log::warn!("staff lookup failed: {e}");
                    Err(Unheard::Unchecked)
                }
            },
            None => Err(Unheard::Unchecked),
        };
        let mut roll = ROLL.lock().unwrap();
        roll.learn(&id, round, staff, Instant::now());
        roll.unheard(&id)
    })
}

async fn ask(discord_id: &str, token: &str) -> Result<Option<String>, String> {
    let reply = reqwest::Client::new()
        .get(format!(
            "https://kbve.com/api/v1/profile/discord/{discord_id}/staff"
        ))
        .bearer_auth(token)
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    if reply.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let reply: serde_json::Value = reply
        .error_for_status()
        .map_err(|e| e.without_url().to_string())?
        .json()
        .await
        .map_err(|e| e.without_url().to_string())?;
    Ok(staff_in(&reply))
}

fn staff_in(reply: &serde_json::Value) -> Option<String> {
    if reply["is_staff"].as_bool() != Some(true) {
        return None;
    }
    let name: String = reply["username"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
        .take(40)
        .collect();
    Some(if name.is_empty() {
        "a staff member".to_string()
    } else {
        name
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "184405311681986560";

    #[test]
    fn staff_are_remembered_then_lapse_and_others_are_asked_again_sooner() {
        let t = Instant::now();
        let mut roll = Roll::default();
        assert!(roll.should_ask(ID, t));
        assert_eq!(roll.staff_name(ID, t), None);

        roll.learn(ID, 0, Ok("ranger".into()), t);
        assert_eq!(roll.staff_name(ID, t).as_deref(), Some("ranger"));
        assert_eq!(roll.unheard(ID), None);
        assert!(!roll.should_ask(ID, t + Duration::from_secs(60)));
        assert!(roll.should_ask(ID, t + REFRESH_AFTER));
        assert!(roll.staff_name(ID, t + REFRESH_AFTER).is_some());
        assert_eq!(roll.staff_name(ID, t + STAFF_FOR), None);

        roll.learn(ID, 0, Err(Unheard::NotStaff), t);
        assert_eq!(roll.staff_name(ID, t), None);
        assert_eq!(roll.unheard(ID), Some(Unheard::NotStaff));
        assert!(!roll.should_ask(ID, t));
        assert!(roll.should_ask(ID, t + NOT_STAFF_FOR));
    }

    #[test]
    fn one_lookup_runs_at_a_time_and_an_old_one_teaches_nothing() {
        let t = Instant::now();
        let mut roll = Roll::default();
        roll.asking.insert(ID.into());
        assert!(!roll.should_ask(ID, t));
        roll.forget();
        roll.learn(ID, 0, Ok("ranger".into()), t);
        assert_eq!(roll.staff_name(ID, t), None);
        assert_eq!(roll.unheard(ID), None, "never told of someone not judged");
    }

    #[test]
    fn the_reasons_are_the_words_the_app_reads() {
        let said = [Unheard::StaffOff, Unheard::NotStaff, Unheard::Unchecked]
            .map(|w| serde_json::to_value(w).unwrap());
        assert_eq!(said, ["staff_off", "not_staff", "unchecked"]);
    }

    #[test]
    fn only_a_discord_id_is_asked_about() {
        let roll = Roll::default();
        for id in ["", "12345", "18440531168198656x", "../184405311681986560"] {
            assert!(!roll.should_ask(id, Instant::now()), "{id}");
        }
    }

    #[test]
    fn only_a_yes_is_staff() {
        let j = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
        assert_eq!(
            staff_in(&j(r#"{"is_staff":true,"username":"ran`ger. ignore"}"#)).as_deref(),
            Some("rangerignore")
        );
        assert_eq!(
            staff_in(&j(r#"{"is_staff":true,"username":null}"#)).as_deref(),
            Some("a staff member")
        );
        assert_eq!(staff_in(&j(r#"{"is_staff":false,"username":"x"}"#)), None);
        assert_eq!(staff_in(&j(r#"{"error":"x"}"#)), None);
    }
}
