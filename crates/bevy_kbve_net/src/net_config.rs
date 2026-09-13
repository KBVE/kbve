//! Shared netcode configuration for KBVE multiplayer.
//!
//! Provides protocol constants, private key loading, and token serialization
//! helpers used by both client and server.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use lightyear::netcode::{CONNECT_TOKEN_BYTES, ConnectToken, USER_DATA_BYTES};

/// Protocol ID — must match between client, server, and token issuer.
/// Bump this when making breaking protocol changes.
pub const KBVE_PROTOCOL_ID: u64 = 0x4B42_5645_0001;

/// Default private key for local development (all zeros).
/// In production, set `GAME_PRIVATE_KEY` env var to a hex-encoded 32-byte key.
pub const DEV_PRIVATE_KEY: [u8; 32] = [0u8; 32];

/// Read `GAME_PRIVATE_KEY` from the environment (hex-encoded 32 bytes),
/// falling back to [`DEV_PRIVATE_KEY`] if unset.
///
/// Prefer [`load_private_key_checked`] for anything that runs in the cluster:
/// this one cannot tell a laptop from production, and the fallback it returns
/// is published in this file.
pub fn load_private_key() -> [u8; 32] {
    match std::env::var("GAME_PRIVATE_KEY") {
        Ok(hex_str) => {
            let bytes = hex::decode(hex_str.trim()).expect("GAME_PRIVATE_KEY must be valid hex");
            assert_eq!(bytes.len(), 32, "GAME_PRIVATE_KEY must be exactly 32 bytes");
            let mut key = [0u8; 32];
            key.copy_from_slice(&bytes);
            key
        }
        Err(_) => DEV_PRIVATE_KEY,
    }
}

/// Whether this process is an Agones game server.
///
/// Agones injects the SDK connection details into the game server container, so
/// the presence of the port is the cheapest honest answer to "am I in the
/// cluster". Checked rather than assumed from any of our own variables, which a
/// misconfigured manifest could leave unset while the pod runs perfectly.
pub fn in_agones_cluster() -> bool {
    std::env::var_os("AGONES_SDK_GRPC_PORT").is_some()
}

/// The netcode signing key, refusing the development fallback where using it
/// would be a vulnerability rather than a convenience.
///
/// The key signs `ConnectToken`s, and the player's identity travels *inside*
/// one, in `user_data`, precisely so a client cannot rename itself. That holds
/// only while the signature is unforgeable. [`DEV_PRIVATE_KEY`] is thirty-two
/// zero bytes written in this file, so a server running on it will accept a
/// token anybody can mint -- including one naming an account that is not
/// theirs. Guests make that a fake display name today; the moment a Supabase
/// token is honoured it is account impersonation.
///
/// Refusing to start is the point. A server that logs a warning and carries on
/// is a server nobody notices, and the warning scrolls away. A pod that will
/// not come up is a deployment that fails loudly, before players arrive.
pub fn load_private_key_checked() -> Result<[u8; 32], String> {
    decide_private_key(
        std::env::var("GAME_PRIVATE_KEY").ok().as_deref(),
        in_agones_cluster(),
    )
}

/// The decision behind [`load_private_key_checked`], as a function of its
/// inputs rather than of the environment, so it can be tested without two
/// tests racing over the same variables.
fn decide_private_key(configured: Option<&str>, in_cluster: bool) -> Result<[u8; 32], String> {
    let Some(hex_str) = configured.map(str::trim).filter(|s| !s.is_empty()) else {
        return if in_cluster {
            Err(
                "GAME_PRIVATE_KEY is unset and this is an Agones game server. The \
                 development key is thirty-two zero bytes published in this crate's source, \
                 so every ConnectToken it signs is forgeable by anyone. Create the netcode \
                 secret the Fleet references and restart."
                    .to_owned(),
            )
        } else {
            Ok(DEV_PRIVATE_KEY)
        };
    };

    let bytes = hex::decode(hex_str).map_err(|e| format!("GAME_PRIVATE_KEY is not hex: {e}"))?;
    if bytes.len() != 32 {
        return Err(format!(
            "GAME_PRIVATE_KEY must be exactly 32 bytes, got {}",
            bytes.len()
        ));
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(&bytes);

    // An explicitly configured all-zero key is the same key, reached by a
    // different mistake -- a secret created from an empty file, or a template
    // never filled in. It is refused for the same reason.
    if in_cluster && key == DEV_PRIVATE_KEY {
        return Err(
            "GAME_PRIVATE_KEY is set to the all-zero development key, which is \
                    published in this crate's source and signs forgeable tokens. Generate a \
                    real one: openssl rand -hex 32"
                .to_owned(),
        );
    }

    Ok(key)
}

/// Encode a [`ConnectToken`] as base64 for HTTP transport.
pub fn token_to_base64(token: ConnectToken) -> Result<String, String> {
    let bytes = token
        .try_into_bytes()
        .map_err(|e| format!("token serialization failed: {e}"))?;
    Ok(BASE64.encode(bytes))
}

/// Decode a base64 string into raw token bytes suitable for
/// [`ConnectToken::try_from_bytes`].
pub fn base64_to_token_bytes(b64: &str) -> Result<[u8; CONNECT_TOKEN_BYTES], String> {
    let decoded = BASE64
        .decode(b64)
        .map_err(|e| format!("base64 decode failed: {e}"))?;
    if decoded.len() != CONNECT_TOKEN_BYTES {
        return Err(format!(
            "expected {CONNECT_TOKEN_BYTES} bytes, got {}",
            decoded.len()
        ));
    }
    let mut buf = [0u8; CONNECT_TOKEN_BYTES];
    buf.copy_from_slice(&decoded);
    Ok(buf)
}

/// Pack a user-ID string (e.g. Supabase UUID) into the 256-byte `user_data`
/// field of a [`ConnectToken`].
///
/// Layout: `[1-byte length][utf-8 bytes][zero padding]`
pub fn pack_user_data(user_id: &str) -> [u8; USER_DATA_BYTES] {
    let mut data = [0u8; USER_DATA_BYTES];
    let id_bytes = user_id.as_bytes();
    let len = id_bytes.len().min(USER_DATA_BYTES - 1);
    data[0] = len as u8;
    data[1..1 + len].copy_from_slice(&id_bytes[..len]);
    data
}

/// Unpack a user-ID string from the 256-byte `user_data` field.
/// Returns `None` if the field is empty or malformed.
pub fn unpack_user_data(data: &[u8; USER_DATA_BYTES]) -> Option<String> {
    let len = data[0] as usize;
    if len == 0 || len >= USER_DATA_BYTES {
        return None;
    }
    String::from_utf8(data[1..1 + len].to_vec()).ok()
}

/// Deterministically derive a netcode `client_id` (u64) from a user UUID string.
/// Uses a simple FNV-1a hash so the same user always gets the same client_id.
pub fn user_id_to_client_id(user_id: &str) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325; // FNV offset basis
    for byte in user_id.bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3); // FNV prime
    }
    // Ensure non-zero (netcode rejects client_id 0)
    if hash == 0 {
        hash = 1;
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_unpack_roundtrip() {
        let uuid = "550e8400-e29b-41d4-a716-446655440000";
        let packed = pack_user_data(uuid);
        let unpacked = unpack_user_data(&packed).unwrap();
        assert_eq!(uuid, unpacked);
    }

    #[test]
    fn pack_empty_returns_none() {
        let packed = pack_user_data("");
        assert!(unpack_user_data(&packed).is_none());
    }

    #[test]
    fn client_id_deterministic() {
        let a = user_id_to_client_id("test-user-123");
        let b = user_id_to_client_id("test-user-123");
        assert_eq!(a, b);
        assert_ne!(a, 0);
    }

    #[test]
    fn client_id_different_for_different_users() {
        let a = user_id_to_client_id("user-a");
        let b = user_id_to_client_id("user-b");
        assert_ne!(a, b);
    }

    const REAL: &str = "7b2c1d4e5f60718293a4b5c6d7e8f90112233445566778899aabbccddeeff001";

    #[test]
    fn a_laptop_with_no_key_gets_the_development_one() {
        assert_eq!(decide_private_key(None, false), Ok(DEV_PRIVATE_KEY));
    }

    #[test]
    fn a_game_server_with_no_key_refuses_to_start() {
        let err = decide_private_key(None, true).expect_err("must not fall back in the cluster");
        assert!(err.contains("GAME_PRIVATE_KEY is unset"), "{err}");
    }

    /// The secret existing is not the same as the secret being real. A secret
    /// created from an empty template lands here, and it is the same forgeable
    /// key reached by a different mistake.
    #[test]
    fn a_game_server_refuses_an_explicitly_zero_key() {
        let zeros = "00".repeat(32);
        let err = decide_private_key(Some(&zeros), true).expect_err("zeros are the dev key");
        assert!(err.contains("all-zero"), "{err}");
    }

    #[test]
    fn a_laptop_may_still_ask_for_zeros() {
        let zeros = "00".repeat(32);
        assert_eq!(decide_private_key(Some(&zeros), false), Ok(DEV_PRIVATE_KEY));
    }

    #[test]
    fn a_real_key_is_accepted_in_the_cluster() {
        let key = decide_private_key(Some(REAL), true).expect("a real key is fine");
        assert_ne!(key, DEV_PRIVATE_KEY);
    }

    #[test]
    fn surrounding_whitespace_does_not_make_a_key_unreadable() {
        // Secrets created with `echo` carry a trailing newline, and that is not
        // a reason to refuse a perfectly good key.
        let padded = format!("  {REAL}\n");
        assert_eq!(
            decide_private_key(Some(&padded), true),
            decide_private_key(Some(REAL), true)
        );
    }

    #[test]
    fn a_short_key_is_refused_rather_than_padded() {
        let err = decide_private_key(Some("abcd"), true).expect_err("2 bytes is not 32");
        assert!(err.contains("32 bytes"), "{err}");
    }

    #[test]
    fn a_non_hex_key_says_so() {
        let err = decide_private_key(Some("zzzz"), true).expect_err("not hex");
        assert!(err.contains("not hex"), "{err}");
    }

    /// An empty variable is how a missing secret arrives when something in the
    /// chain substitutes rather than omits it.
    #[test]
    fn an_empty_key_is_treated_as_unset() {
        let err = decide_private_key(Some("   "), true).expect_err("empty is unset");
        assert!(err.contains("unset"), "{err}");
    }
}
