//! Making sure a signed-in player has the username the door reads.
//!
//! The door admits an account by the `kbve_username` claim, and GoTrue's
//! access-token hook can only sign what `profile.username` already holds. A
//! player who signs in from this desktop build and has never used the rest of
//! the stack has no row there, so the claim is absent and the server names them
//! after their address or a hash of their id -- a name that is theirs on this
//! fleet and nowhere else, and not the one their friends see in chat.
//!
//! `profile.proxy_add_username` is the call the stack already offers a signed-in
//! player for choosing one, so nothing here is privileged: the database keeps
//! format, banlist, reservations and uniqueness, and an account still ends up
//! with exactly one row. What this adds is the first candidate, taken from the
//! handle the player already chose at their provider.
//!
//! The claim is signed, so the token in hand can never gain it. Claiming is
//! half the job; the session is refreshed and the door asked again, which is the
//! same re-knock a mid-session sign-in already does.

use bevy::prelude::*;
use bevy_supa::{AuthEvent, SupabaseAuth};
use crossbeam_channel::{Receiver, TryRecvError, bounded};

use super::status::Status;

/// Names to try before leaving the player under whatever the door calls them.
const ATTEMPTS: u8 = 5;

/// `profile.username`'s own limits, so a candidate is not sent to be refused.
const MAX_NAME: usize = 63;
const MIN_NAME: usize = 3;

/// Short enough that a suffix still fits under [`MAX_NAME`].
const MAX_BASE: usize = 24;

const RPC: &str = "proxy_add_username";
const SCHEMA: &str = "profile";

/// What the database said, in the terms this module acts on.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Answer {
    /// The name is theirs now, or was already.
    Named,
    /// Somebody else holds it, or holds a reservation on it.
    Taken,
    /// Banned or malformed: no suffix rescues this base.
    Refused,
    /// Anything this cannot read. Trying again would be guessing.
    Failed(String),
}

#[derive(Resource, Default)]
pub struct Naming {
    waiting: Option<Receiver<Answer>>,
    base: String,
    sub: String,
    attempts: u8,
    /// Set once the account is named, or once naming it has failed: the game
    /// asks for a token on every knock and a refused claim stays refused.
    settled: bool,
}

pub struct NamingPlugin;

impl Plugin for NamingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Naming>()
            .add_systems(Update, (noticed, answered));
    }
}

/// A sign-in, or a refresh, is where a missing claim shows up.
fn noticed(
    mut events: MessageReader<AuthEvent>,
    auth: Res<SupabaseAuth>,
    mut naming: ResMut<Naming>,
    mut status: ResMut<Status>,
) {
    for event in events.read() {
        let session = match event {
            AuthEvent::SignedIn(session) | AuthEvent::Refreshed(session) => session,
            AuthEvent::SignedOut => {
                // Another account may need a different name.
                *naming = Naming::default();
                continue;
            }
            AuthEvent::Failed(_) => continue,
        };

        if !claim_of(&session.access_token).is_empty() {
            // The refresh that carried the name in is what the door needs to
            // see, so ask it again under it.
            if naming.waiting.is_none() && !naming.base.is_empty() && !naming.settled {
                naming.settled = true;
                info!("signed in as {}", claim_of(&session.access_token));
                *status = Status::Asking;
            }
            continue;
        }

        if naming.settled || naming.waiting.is_some() {
            continue;
        }

        naming.sub = session.user.id.clone();
        naming.base = candidate_for(
            &session.user.user_metadata,
            session.user.email.as_deref(),
            &naming.sub,
        );
        naming.attempts = 0;
        try_next(&auth, &mut naming, &mut status);
    }
}

/// Polls the call rather than blocking the world on it, the same way
/// [`super::signin`] waits for a browser.
fn answered(auth: Res<SupabaseAuth>, mut naming: ResMut<Naming>, mut status: ResMut<Status>) {
    let Some(rx) = naming.waiting.as_ref() else {
        return;
    };

    match rx.try_recv() {
        Ok(Answer::Named) => {
            naming.waiting = None;
            // The claim rides the next token, not this one.
            auth.refresh_session();
        }
        Ok(Answer::Taken) => {
            naming.waiting = None;
            try_next(&auth, &mut naming, &mut status);
        }
        Ok(Answer::Refused) => {
            naming.waiting = None;
            // Suffixing a banned word leaves it banned, so the base goes.
            naming.base = fallback_for(&naming.sub.clone());
            try_next(&auth, &mut naming, &mut status);
        }
        Ok(Answer::Failed(why)) => {
            naming.waiting = None;
            give_up(&mut naming, &mut status);
            warn!("could not claim a username for this account: {why}");
        }
        Err(TryRecvError::Empty) => {}
        Err(TryRecvError::Disconnected) => {
            naming.waiting = None;
            give_up(&mut naming, &mut status);
            warn!("the username call ended without an answer");
        }
    }
}

/// Nothing else will name this account, so knock anyway: arriving as the
/// account under a name the door invents beats staying a guest.
fn give_up(naming: &mut Naming, status: &mut Status) {
    naming.settled = true;
    *status = Status::Asking;
}

fn try_next(auth: &SupabaseAuth, naming: &mut Naming, status: &mut Status) {
    if naming.attempts >= ATTEMPTS {
        warn!("gave up naming this account after {ATTEMPTS} tries");
        give_up(naming, status);
        return;
    }

    let candidate = if naming.attempts == 0 {
        naming.base.clone()
    } else {
        suffixed(&naming.base)
    };
    naming.attempts += 1;

    let (tx, rx) = bounded(1);
    naming.waiting = Some(rx);

    auth.client().rpc(
        RPC,
        Some(SCHEMA),
        &serde_json::json!({ "p_username": candidate }),
        move |result| {
            let _ = tx.send(read(result));
        },
    );
}

/// The database's complaint, read for what to do about it rather than for
/// display: these are the messages `profile.username`'s functions raise.
fn read(result: Result<Vec<u8>, bevy_supa::SupabaseError>) -> Answer {
    let Err(error) = result else {
        return Answer::Named;
    };

    let said = error.to_string().to_lowercase();

    if said.contains("already has a username") || said.contains("already set") {
        return Answer::Named;
    }
    if said.contains("taken") || said.contains("reserved") {
        return Answer::Taken;
    }
    if said.contains("not allowed") || said.contains("may only contain") {
        return Answer::Refused;
    }
    Answer::Failed(error.to_string())
}

/// Lowercase, `[a-z0-9_-]`, no separator at either end.
fn sanitize(raw: &str) -> String {
    let kept: String = raw
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_' || *c == '-')
        .take(MAX_BASE)
        .collect();
    kept.trim_matches(['-', '_']).to_string()
}

/// A name the player would recognise as theirs, in the order they would: the
/// handle they chose at their provider, the name they display under, then the
/// half of their address in front of the `@`. Never the whole address, which
/// other players see. `xn--` is reserved by the table, so a handle that
/// sanitises into one is not one.
fn candidate_for(metadata: &serde_json::Value, email: Option<&str>, sub: &str) -> String {
    let from_meta = [
        "user_name",
        "preferred_username",
        "nickname",
        "name",
        "full_name",
    ]
    .into_iter()
    .filter_map(|key| metadata.get(key).and_then(serde_json::Value::as_str));

    let local = email.and_then(|address| address.split('@').next());

    for seed in from_meta.chain(local) {
        let cleaned = sanitize(seed);
        if cleaned.len() >= MIN_NAME && !cleaned.starts_with("xn--") {
            return cleaned;
        }
    }

    fallback_for(sub)
}

/// A name no rule refuses and nothing collides with by accident.
fn fallback_for(sub: &str) -> String {
    let digits: String = sub
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .take(6)
        .collect();
    format!(
        "player-{:0<6}",
        digits.replace(|c: char| !c.is_ascii_hexdigit(), "0")
    )
}

/// The clock, because the game links no random-number crate and this only has
/// to differ from the candidate that was just refused.
fn suffixed(base: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.subsec_nanos())
        .unwrap_or(1);
    let suffix = format!("{:04x}", nanos & 0xffff);
    let room = MAX_NAME - suffix.len() - 1;
    format!("{}-{suffix}", &base[..base.len().min(room)])
}

/// The `kbve_username` claim on a session token, or `""`.
///
/// Read off the token rather than off the user, because the token is what the
/// door reads: a name in `user_metadata` that the hook has not signed yet would
/// say the opposite of what the server is about to answer. Unverified on
/// purpose -- the server verifies; this only decides whether to ask.
pub(super) fn claim_of(token: &str) -> String {
    let Some(payload) = token.split('.').nth(1) else {
        return String::new();
    };
    let Some(bytes) = base64url(payload) else {
        return String::new();
    };
    let Ok(claims) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return String::new();
    };
    claims
        .get("kbve_username")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// Unpadded base64url, which is the only base64 this game decodes: a crate for
/// it would be a dependency for twenty lines.
fn base64url(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut acc: u32 = 0;
    let mut bits = 0u32;

    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            b'=' => break,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }

    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_supa::SupabaseError;

    fn token(claims: serde_json::Value) -> String {
        let payload = serde_json::to_vec(&claims).expect("claims");
        format!("header.{}.signature", base64url_encode(&payload))
    }

    /// Only the tests need to encode; the game decodes.
    fn base64url_encode(bytes: &[u8]) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let mut block = [0u8; 3];
            block[..chunk.len()].copy_from_slice(chunk);
            let packed =
                (u32::from(block[0]) << 16) | (u32::from(block[1]) << 8) | u32::from(block[2]);
            let digits = chunk.len() + 1;
            for index in 0..digits {
                out.push(ALPHABET[((packed >> (18 - 6 * index)) & 0x3f) as usize] as char);
            }
        }
        out
    }

    #[test]
    fn a_claim_is_read_off_the_token() {
        assert_eq!(
            claim_of(&token(serde_json::json!({ "kbve_username": "sabin" }))),
            "sabin"
        );
    }

    #[test]
    fn a_token_without_a_claim_names_nobody() {
        assert_eq!(claim_of(&token(serde_json::json!({ "sub": "x" }))), "");
        assert_eq!(
            claim_of(&token(serde_json::json!({ "kbve_username": " " }))),
            ""
        );
        assert_eq!(claim_of("not-a-token"), "");
        assert_eq!(claim_of(""), "");
        assert_eq!(claim_of("header.!!!!.signature"), "");
    }

    #[test]
    fn the_provider_handle_is_the_first_candidate() {
        assert_eq!(
            candidate_for(
                &serde_json::json!({ "user_name": "Sabin_Figaro", "full_name": "Sabin" }),
                Some("sabin@kbve.com"),
                "0a1b"
            ),
            "sabin_figaro"
        );
    }

    #[test]
    fn a_display_name_then_an_address_stand_in_for_it() {
        assert_eq!(
            candidate_for(
                &serde_json::json!({ "name": "Cyan Garamonde" }),
                None,
                "0a1b"
            ),
            "cyangaramonde"
        );
        assert_eq!(
            candidate_for(&serde_json::json!({}), Some("cyan@kbve.com"), "0a1b"),
            "cyan"
        );
    }

    #[test]
    fn an_address_is_never_the_whole_address() {
        assert!(
            !candidate_for(&serde_json::json!({}), Some("cyan@kbve.com"), "0a1b").contains('@')
        );
    }

    #[test]
    fn a_handle_that_sanitises_to_nothing_usable_is_skipped() {
        let sub = "0a1b2c3d-4e5f-6a7b-8c9d-0e1f2a3b4c5d";
        for handle in ["☃☃x!", "xn--abc", "--", ""] {
            assert_eq!(
                candidate_for(&serde_json::json!({ "user_name": handle }), None, sub),
                fallback_for(sub),
                "{handle:?}"
            );
        }
    }

    #[test]
    fn every_candidate_is_one_the_table_accepts() {
        let acceptable = |name: &str| {
            (MIN_NAME..=MAX_NAME).contains(&name.len())
                && name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
        };

        for name in [
            candidate_for(
                &serde_json::json!({ "user_name": "--Sabin--" }),
                None,
                "0a1b",
            ),
            candidate_for(&serde_json::json!({}), None, "not-hex-at-all"),
            fallback_for(""),
            suffixed(&"a".repeat(MAX_BASE)),
        ] {
            assert!(acceptable(&name), "{name:?}");
        }
    }

    #[test]
    fn a_suffix_does_not_grow_a_name_past_the_limit() {
        assert!(suffixed(&"b".repeat(MAX_NAME)).len() <= MAX_NAME);
    }

    #[test]
    fn what_the_database_said_decides_the_next_move() {
        let http = |message: &str| {
            Err(SupabaseError::HttpError {
                status: 409,
                message: message.to_string(),
            })
        };

        assert_eq!(read(Ok(Vec::new())), Answer::Named);
        assert_eq!(
            read(http("Username already set for this user")),
            Answer::Named
        );
        assert_eq!(
            read(http("Username \"sabin\" is reserved by another user.")),
            Answer::Taken
        );
        assert_eq!(read(http("Username is not allowed")), Answer::Refused);
        assert!(matches!(read(http("upstream is down")), Answer::Failed(_)));
    }
}
