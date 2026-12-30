#![cfg(feature = "json")]

use kbve_proto::json;
use kbve_proto::kbve::platform::v1::{
    FirewallBanEffect, FirewallCheckRequest, FirewallLimitAction, FirewallLimitKind,
    FirewallMatchKind, FirewallSnapshot, FirewallSubjectKind, FirewallSurface,
};
use serde_json::{Value, json};

const FIXTURE: &str = include_str!("fixtures/firewall_snapshot.json");

fn rows() -> Value {
    serde_json::from_str(FIXTURE).unwrap()
}

#[test]
fn a_snapshot_reads_with_its_bans_words_and_limits() {
    let s: FirewallSnapshot = json::from_str(FIXTURE).unwrap();
    assert_eq!((s.version, s.normalization), (42, 1));
    let global = &s.bans[0];
    assert_eq!(global.surface(), FirewallSurface::Global);
    assert_eq!(global.effect(), FirewallBanEffect::Ban);
    assert_eq!(
        global.subject.as_ref().unwrap().kind(),
        FirewallSubjectKind::User
    );
    assert!(s.bans[1].expires_at.is_none() && s.bans[1].public_reason.is_none());
    assert_eq!(s.words[1].match_kind(), FirewallMatchKind::Regex);
    assert!(s.words[1].surfaces.is_empty());
}

#[test]
fn one_limit_throttles_then_kicks_and_one_name_counts_two_keys() {
    let s: FirewallSnapshot = json::from_str(FIXTURE).unwrap();
    let chat = &s.limits[0];
    let actions: Vec<_> = chat.steps.iter().map(|x| (x.max, x.action())).collect();
    assert_eq!(
        actions,
        [
            (10, FirewallLimitAction::Throttle),
            (30, FirewallLimitAction::Kick)
        ]
    );
    assert_eq!(s.limits[1].name, s.limits[2].name);
    assert_ne!(s.limits[1].key, s.limits[2].key);
    assert!(s.limits[1].count_refused_only);
    assert_eq!(s.limits[3].kind(), FirewallLimitKind::Concurrent);
    assert_eq!(s.limits[3].window_secs, 0);
}

#[test]
fn a_snapshot_writes_back_what_it_read() {
    let s: FirewallSnapshot = json::from_str(FIXTURE).unwrap();
    let out = json::to_value(&s).unwrap();
    assert_eq!(out["version"], 42u64);
    assert_eq!(out["words"][0]["surfaces"][1], "FIREWALL_SURFACE_PROFILE");
    assert_eq!(json::from_value::<FirewallSnapshot>(out).unwrap(), s);
}

#[test]
fn an_unknown_key_or_enum_name_is_refused() {
    let mut row = rows();
    row["bans"][0]["surfce"] = json!("FIREWALL_SURFACE_CHAT");
    assert!(json::from_value::<FirewallSnapshot>(row).is_err());
    let mut row = rows();
    row["bans"][0]["surface"] = json!("GLOBAL");
    assert!(json::from_value::<FirewallSnapshot>(row).is_err());
}

#[test]
fn a_snapshot_ban_carries_no_staff_reason_or_identity() {
    let mut row = rows();
    row["bans"][0]["reason"] = json!("staff only");
    assert!(json::from_value::<FirewallSnapshot>(row).is_err());
    let mut row = rows();
    row["bans"][0]["created_by"] = json!("5f1c2b3a-0d4e-4f6a-8b7c-9d0e1f2a3b4d");
    assert!(json::from_value::<FirewallSnapshot>(row).is_err());
}

#[test]
fn a_chat_line_counts_its_send_and_repeat_limits_in_order() {
    let r: FirewallCheckRequest = json::from_value(json!({
        "surface": "FIREWALL_SURFACE_CHAT",
        "subjects": [{ "kind": "FIREWALL_SUBJECT_KIND_NICK", "value": "bob" }],
        "write": true,
        "limits": ["send", "repeat"],
        "text": "hello"
    }))
    .unwrap();
    assert_eq!(r.limits, ["send", "repeat"]);
    assert_eq!(r.text.as_deref(), Some("hello"));
}
