//! How a snapshot is held in Valkey: the protobuf bytes in base64.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use kbve_proto::kbve::platform::v1::FirewallSnapshot;
use prost::Message;

/// The one key `services/firewall` writes and every reader takes the rules from.
pub const SNAPSHOT_KEY: &str = "fw:snapshot";

pub fn encode(s: &FirewallSnapshot) -> String {
    STANDARD.encode(s.encode_to_vec())
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("snapshot is not base64: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("snapshot is not a FirewallSnapshot: {0}")]
    Proto(#[from] prost::DecodeError),
}

pub fn decode(s: &str) -> Result<FirewallSnapshot, Error> {
    Ok(FirewallSnapshot::decode(
        STANDARD.decode(s.trim())?.as_slice(),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kbve_proto::kbve::platform::v1::FirewallWordRule;

    #[test]
    fn a_snapshot_reads_back_as_written() {
        let s = FirewallSnapshot {
            version: 9,
            generated_at: "2026-12-05T10:00:00Z".into(),
            normalization: crate::NORMALIZATION,
            words: vec![FirewallWordRule {
                id: "w".into(),
                pattern: "badthing".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(decode(&encode(&s)).unwrap(), s);
        assert!(decode("not base64!").is_err());
        assert!(decode(&STANDARD.encode([0xff, 0xff])).is_err());
    }
}
