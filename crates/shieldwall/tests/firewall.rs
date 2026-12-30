use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use http::HeaderMap;
use jiff::Timestamp;
use kbve_proto::json;
use kbve_proto::kbve::platform::v1::{
    FirewallBanEffect as Effect, FirewallBanEntry, FirewallCause as Cause, FirewallCheckRequest,
    FirewallLimitAction as LimitAction, FirewallLimitKind, FirewallLimitRule, FirewallLimitStep,
    FirewallMatchKind, FirewallSnapshot, FirewallSubject, FirewallSubjectKind as Kind,
    FirewallSurface as Surface, FirewallVerdict as V, FirewallWordAction, FirewallWordCategory,
    FirewallWordRule,
};
use shieldwall::{Bans, Counter, Firewall, Local, NoStore, REPEAT, canonical, client_ip};

fn subject(kind: Kind, value: &str) -> FirewallSubject {
    FirewallSubject {
        kind: kind as i32,
        value: value.into(),
    }
}

fn ban(id: &str, kind: Kind, value: &str, surface: Surface, effect: Effect) -> FirewallBanEntry {
    FirewallBanEntry {
        id: id.into(),
        subject: Some(subject(kind, value)),
        surface: surface as i32,
        effect: effect as i32,
        ..Default::default()
    }
}

fn window(
    surface: Surface,
    name: &str,
    key: Kind,
    secs: u32,
    steps: &[(u32, LimitAction)],
) -> FirewallLimitRule {
    FirewallLimitRule {
        surface: surface as i32,
        name: name.into(),
        key: key as i32,
        kind: FirewallLimitKind::Window as i32,
        window_secs: secs,
        steps: steps
            .iter()
            .map(|&(max, a)| FirewallLimitStep {
                max,
                action: a as i32,
            })
            .collect(),
        count_refused_only: false,
    }
}

fn snapshot(version: u64) -> FirewallSnapshot {
    FirewallSnapshot {
        version,
        normalization: shieldwall::NORMALIZATION,
        ..Default::default()
    }
}

fn chat(
    subjects: Vec<FirewallSubject>,
    limits: &[&str],
    text: Option<&str>,
    write: bool,
) -> FirewallCheckRequest {
    FirewallCheckRequest {
        surface: Surface::Chat as i32,
        subjects,
        write,
        limits: limits.iter().map(|s| s.to_string()).collect(),
        text: text.map(Into::into),
    }
}

fn verdict(r: &kbve_proto::kbve::platform::v1::FirewallCheckResult) -> (V, Cause) {
    (
        V::try_from(r.verdict).unwrap(),
        Cause::try_from(r.cause).unwrap(),
    )
}

const USER: &str = "5f1c2b3a-0d4e-4f6a-8b7c-9d0e1f2a3b4c";

#[test]
fn a_subject_is_spelled_as_the_schema_spells_it() {
    let up = "{5F1C2B3A0D4E4F6A8B7C9D0E1F2A3B4C}";
    assert_eq!(canonical(Kind::User, up).as_deref(), Some(USER));
    assert_eq!(
        canonical(Kind::User, "5f1c-2b3a-0d4e-4f6a-8b7c-9d0e-1f2a-3b4c").as_deref(),
        Some(USER)
    );
    for bad in [
        "5f1c2b3a",
        "5f1c2b3a--0d4e4f6a8b7c9d0e1f2a3b4c",
        "-5f1c2b3a0d4e4f6a8b7c9d0e1f2a3b4c",
        "5f1c2b3a0d4e4f6a8b7c9d0e1f2a3b4c-",
        "5f1c2-b3a0d4e4f6a8b7c9d0e1f2a3b4c",
    ] {
        assert_eq!(canonical(Kind::User, bad), None, "{bad}");
    }
    assert_eq!(
        canonical(Kind::Steam, "18446744073709551615").as_deref(),
        Some("18446744073709551615")
    );
    for bad in [
        "18446744073709551616",
        "0123",
        "",
        "12a",
        "184467440737095516150",
    ] {
        assert_eq!(canonical(Kind::Steam, bad), None, "{bad}");
    }
    assert_eq!(canonical(Kind::Nick, "BoB").as_deref(), Some("bob"));
    for bad in ["", "a b", "a,b", "a@b", "a!b", "a*", "a?"] {
        assert_eq!(canonical(Kind::Nick, bad), None, "{bad}");
    }
    assert_eq!(canonical(Kind::ApiKey, "Ab_-9").as_deref(), Some("Ab_-9"));
    assert_eq!(canonical(Kind::ApiKey, "a.b"), None);
    assert_eq!(
        canonical(Kind::Ip, "::ffff:10.1.2.3").as_deref(),
        Some("10.1.2.3")
    );
    assert_eq!(
        canonical(Kind::Ip, "::ffff:10.1.2.3/112").as_deref(),
        Some("10.1.0.0/16")
    );
    assert_eq!(
        canonical(Kind::Ip, "10.1.2.3/16").as_deref(),
        Some("10.1.0.0/16")
    );
    assert_eq!(
        canonical(Kind::Ip, "10.1.2.3/32").as_deref(),
        Some("10.1.2.3")
    );
    assert_eq!(
        canonical(Kind::Ip, "2001:db8::1/48").as_deref(),
        Some("2001:db8::/48")
    );
    for bad in [
        "10.1.2.3/33",
        "10.1.2.3/",
        "10.1.2.3/+8",
        "10.1.2",
        "::1/129",
    ] {
        assert_eq!(canonical(Kind::Ip, bad), None, "{bad}");
    }
}

#[test]
fn a_ban_holds_on_its_surface_until_it_expires() {
    let mut chat_only = ban("a", Kind::User, USER, Surface::Chat, Effect::Ban);
    chat_only.expires_at = Some("2030-01-01T00:00:00Z".into());
    let b = Bans::new(&[chat_only]).unwrap();
    let who = [subject(Kind::User, &USER.to_uppercase())];
    let before: Timestamp = "2029-12-31T23:59:59Z".parse().unwrap();
    let after: Timestamp = "2030-01-01T00:00:00Z".parse().unwrap();
    assert!(b.effect(&who, Surface::Chat, before).is_some());
    assert!(b.effect(&who, Surface::Forum, before).is_none());
    assert!(b.effect(&who, Surface::Chat, after).is_none());

    let g = Bans::new(&[ban("g", Kind::User, USER, Surface::Global, Effect::Mute)]).unwrap();
    assert!(g.effect(&who, Surface::Forum, before).is_some());
}

#[test]
fn an_address_is_held_by_any_range_around_it() {
    let b = Bans::new(&[
        ban(
            "r",
            Kind::Ip,
            "203.0.113.0/24",
            Surface::Global,
            Effect::Mute,
        ),
        ban("h", Kind::Ip, "198.51.100.7", Surface::Global, Effect::Ban),
        ban(
            "6",
            Kind::Ip,
            "2001:db8:1::/48",
            Surface::Global,
            Effect::Ban,
        ),
    ])
    .unwrap();
    let now = Timestamp::now();
    let effect = |ip: &str| {
        b.effect(&[subject(Kind::Ip, ip)], Surface::Chat, now)
            .map(|n| Effect::try_from(n.effect).unwrap())
    };
    assert_eq!(effect("203.0.113.200"), Some(Effect::Mute));
    assert_eq!(effect("::ffff:203.0.113.9"), Some(Effect::Mute));
    assert_eq!(effect("203.0.113.0/25"), Some(Effect::Mute));
    assert_eq!(effect("203.0.112.0/23"), None);
    assert_eq!(effect("203.0.114.1"), None);
    assert_eq!(effect("198.51.100.7"), Some(Effect::Ban));
    assert_eq!(effect("198.51.100.8"), None);
    assert_eq!(effect("2001:db8:1:ffff::1"), Some(Effect::Ban));
    assert_eq!(effect("2001:db8:2::1"), None);
    assert_eq!(effect("not an address"), None);
}

#[test]
fn the_strongest_ban_on_any_subject_answers() {
    let mut short = ban("1", Kind::User, USER, Surface::Global, Effect::Ban);
    short.expires_at = Some("2099-01-01T00:00:00Z".into());
    short.public_reason = Some("short".into());
    let mut long = ban("2", Kind::Nick, "bob", Surface::Chat, Effect::Ban);
    long.public_reason = Some("long".into());
    let b = Bans::new(&[
        ban("0", Kind::User, USER, Surface::Global, Effect::Hide),
        short,
        long,
        ban("3", Kind::Ip, "10.0.0.0/16", Surface::Global, Effect::Mute),
    ])
    .unwrap();
    let n = b
        .effect(
            &[
                subject(Kind::Ip, "10.0.0.1"),
                subject(Kind::User, USER),
                subject(Kind::Nick, "BOB"),
            ],
            Surface::Chat,
            Timestamp::now(),
        )
        .unwrap();
    assert_eq!(n.effect, Effect::Ban as i32);
    assert_eq!(n.public_reason.as_deref(), Some("long"));
    assert_eq!(n.expires_at, None);
}

#[test]
fn a_bad_ban_refuses_the_whole_list() {
    let mut late = ban("t", Kind::User, USER, Surface::Global, Effect::Ban);
    late.expires_at = Some("next tuesday".into());
    for bad in [
        ban("x", Kind::Ip, "10.0.0.1", Surface::Chat, Effect::Ban),
        ban("x", Kind::Ip, "nope", Surface::Global, Effect::Ban),
        ban("x", Kind::User, "nope", Surface::Global, Effect::Ban),
        ban("x", Kind::Unspecified, USER, Surface::Global, Effect::Ban),
        ban("x", Kind::User, USER, Surface::Unspecified, Effect::Ban),
        ban("x", Kind::User, USER, Surface::Global, Effect::Unspecified),
        late,
    ] {
        let ok = ban("ok", Kind::Nick, "bob", Surface::Global, Effect::Ban);
        assert!(Bans::new(&[ok, bad.clone()]).is_err(), "{bad:?}");
    }
}

#[tokio::test]
async fn a_ban_refuses_a_mute_refuses_writes_and_a_hide_is_only_reported() {
    let fw = Firewall::new(&[], NoStore).unwrap();
    let mut s = snapshot(1);
    s.bans = vec![
        ban("b", Kind::Nick, "banned", Surface::Global, Effect::Ban),
        ban("m", Kind::Nick, "muted", Surface::Chat, Effect::Mute),
        ban("h", Kind::Nick, "hidden", Surface::Chat, Effect::Hide),
    ];
    fw.install(&s).unwrap();
    let ask = |nick: &str, write| chat(vec![subject(Kind::Nick, nick)], &[], None, write);
    let r = fw.check(&ask("Banned", false)).await;
    assert_eq!(verdict(&r), (V::Refuse, Cause::Ban));
    assert_eq!(r.ban.unwrap().effect, Effect::Ban as i32);
    assert_eq!(
        verdict(&fw.check(&ask("muted", true)).await),
        (V::Refuse, Cause::Ban)
    );
    let r = fw.check(&ask("muted", false)).await;
    assert_eq!(verdict(&r), (V::Allow, Cause::None));
    assert_eq!(r.ban.unwrap().effect, Effect::Mute as i32);
    let r = fw.check(&ask("hidden", true)).await;
    assert_eq!(verdict(&r), (V::Allow, Cause::None));
    assert_eq!(r.ban.unwrap().effect, Effect::Hide as i32);
    assert!(fw.check(&ask("someone", true)).await.ban.is_none());
}

fn send_limit() -> FirewallLimitRule {
    window(
        Surface::Chat,
        "send",
        Kind::Nick,
        10,
        &[(10, LimitAction::Throttle), (30, LimitAction::Kick)],
    )
}

#[tokio::test]
async fn a_flood_is_throttled_then_kicked_without_a_store_or_a_snapshot() {
    let fw = Firewall::new(&[send_limit()], NoStore).unwrap();
    let ask = |nick: &str| chat(vec![subject(Kind::Nick, nick)], &["send"], None, true);
    for _ in 0..10 {
        assert_eq!(
            verdict(&fw.check(&ask("bob")).await),
            (V::Allow, Cause::None)
        );
    }
    let r = fw.check(&ask("BOB")).await;
    assert_eq!(verdict(&r), (V::Throttle, Cause::Limit));
    assert!(r.retry_after_ms.is_some_and(|ms| ms > 0 && ms <= 10_000));
    for _ in 0..19 {
        fw.check(&ask("bob")).await;
    }
    assert_eq!(
        verdict(&fw.check(&ask("bob")).await),
        (V::Kick, Cause::Limit)
    );
    assert_eq!(
        verdict(&fw.check(&ask("alice")).await),
        (V::Allow, Cause::None)
    );
    assert!(!fw.health().loaded);
}

#[tokio::test]
async fn a_snapshot_limit_overrides_the_default() {
    let fw = Firewall::new(&[send_limit()], NoStore).unwrap();
    let mut s = snapshot(1);
    s.limits = vec![window(
        Surface::Chat,
        "send",
        Kind::Nick,
        10,
        &[(1, LimitAction::Refuse)],
    )];
    fw.install(&s).unwrap();
    let ask = chat(vec![subject(Kind::Nick, "bob")], &["send"], None, true);
    assert_eq!(verdict(&fw.check(&ask).await), (V::Allow, Cause::None));
    assert_eq!(verdict(&fw.check(&ask).await), (V::Refuse, Cause::Limit));
}

/// A shared store that can go down mid-run.
#[derive(Default)]
struct Flaky {
    down: AtomicBool,
    counts: Mutex<HashMap<String, u64>>,
}

impl Counter for &Flaky {
    async fn add(&self, key: &str, by: u64, _: Duration) -> Option<u64> {
        if self.down.load(Ordering::Relaxed) {
            return None;
        }
        let mut m = self.counts.lock().unwrap();
        if by == 0 {
            return Some(m.get(key).copied().unwrap_or(0));
        }
        let n = m.entry(key.into()).or_default();
        *n += by;
        Some(*n)
    }

    async fn left(&self, _: &str, _: Duration) -> Option<Duration> {
        (!self.down.load(Ordering::Relaxed)).then_some(Duration::from_secs(7))
    }
}

#[tokio::test]
async fn a_store_outage_keeps_the_limit_per_process() {
    let store = Flaky::default();
    let fw = Firewall::new(&[send_limit()], &store).unwrap();
    let ask = chat(vec![subject(Kind::Nick, "bob")], &["send"], None, true);
    for _ in 0..10 {
        fw.check(&ask).await;
    }
    let r = fw.check(&ask).await;
    assert_eq!(verdict(&r), (V::Throttle, Cause::Limit));
    assert_eq!(r.retry_after_ms, Some(7000));
    assert_eq!(
        store.counts.lock().unwrap().get("fw:rl:chat:send:nick:bob"),
        Some(&11)
    );

    store.down.store(true, Ordering::Relaxed);
    for _ in 0..10 {
        assert_eq!(verdict(&fw.check(&ask).await), (V::Allow, Cause::None));
    }
    assert_eq!(verdict(&fw.check(&ask).await), (V::Throttle, Cause::Limit));
}

#[tokio::test]
async fn the_same_text_again_is_counted_by_repeat() {
    let repeat = window(
        Surface::Chat,
        REPEAT,
        Kind::Nick,
        30,
        &[(2, LimitAction::Refuse)],
    );
    let fw = Firewall::new(&[repeat], NoStore).unwrap();
    let say = |t: &str| chat(vec![subject(Kind::Nick, "bob")], &[REPEAT], Some(t), true);
    assert_eq!(
        verdict(&fw.check(&say("hello there")).await),
        (V::Allow, Cause::None)
    );
    assert_eq!(
        verdict(&fw.check(&say("HELLO, there!")).await),
        (V::Allow, Cause::None)
    );
    assert_eq!(
        verdict(&fw.check(&say("h e l l o th3re")).await),
        (V::Refuse, Cause::Repeat)
    );
    assert_eq!(
        verdict(&fw.check(&say("something else")).await),
        (V::Allow, Cause::None)
    );
    for _ in 0..2 {
        fw.check(&say("🙂🙂")).await;
    }
    assert_eq!(
        verdict(&fw.check(&say("🙂🙂")).await),
        (V::Refuse, Cause::Repeat)
    );
    assert_eq!(
        verdict(&fw.check(&say("🙃🙃")).await),
        (V::Allow, Cause::None)
    );
    let quiet = chat(vec![subject(Kind::Nick, "bob")], &[REPEAT], None, true);
    assert_eq!(verdict(&fw.check(&quiet).await), (V::Allow, Cause::None));
}

#[tokio::test]
async fn a_refused_only_limit_counts_only_refusals() {
    let mut lookup = window(
        Surface::Api,
        "lookup",
        Kind::Ip,
        60,
        &[(2, LimitAction::Refuse)],
    );
    lookup.count_refused_only = true;
    let fw = Firewall::new(&[lookup], NoStore).unwrap();
    let ask = FirewallCheckRequest {
        surface: Surface::Api as i32,
        subjects: vec![subject(Kind::Ip, "198.51.100.1")],
        limits: vec!["lookup".into()],
        ..Default::default()
    };
    for _ in 0..5 {
        assert_eq!(verdict(&fw.check(&ask).await), (V::Allow, Cause::None));
    }
    for _ in 0..3 {
        fw.refused(&ask).await;
    }
    assert_eq!(verdict(&fw.check(&ask).await), (V::Refuse, Cause::Limit));
}

#[tokio::test]
async fn bans_answer_before_limits_and_limits_before_text() {
    let store = Flaky::default();
    let fw = Firewall::new(&[send_limit()], &store).unwrap();
    let mut s = snapshot(1);
    s.bans = vec![ban("b", Kind::Nick, "banned", Surface::Chat, Effect::Ban)];
    s.words = vec![FirewallWordRule {
        id: "w".into(),
        pattern: "badword".into(),
        match_kind: FirewallMatchKind::Word as i32,
        category: FirewallWordCategory::Profanity as i32,
        action: FirewallWordAction::Block as i32,
        ..Default::default()
    }];
    fw.install(&s).unwrap();
    let say = |nick: &str| {
        chat(
            vec![subject(Kind::Nick, nick)],
            &["send"],
            Some("a b4dword"),
            true,
        )
    };
    assert_eq!(
        verdict(&fw.check(&say("banned")).await),
        (V::Refuse, Cause::Ban)
    );
    let r = fw.check(&say("bob")).await;
    assert_eq!(verdict(&r), (V::Refuse, Cause::Word));
    assert_eq!(r.word_category, FirewallWordCategory::Profanity as i32);
    assert_eq!(r.snapshot_version, 1);
    for _ in 0..9 {
        fw.check(&say("bob")).await;
    }
    assert_eq!(
        verdict(&fw.check(&say("bob")).await),
        (V::Throttle, Cause::Limit)
    );
    for _ in 0..40 {
        let r = fw.check(&say("banned")).await;
        assert_eq!(verdict(&r), (V::Refuse, Cause::Ban));
    }
    let counts = store.counts.lock().unwrap();
    assert_eq!(counts.get("fw:rl:chat:send:nick:bob"), Some(&11));
    assert_eq!(counts.get("fw:rl:chat:send:nick:banned"), None);
}

#[test]
fn only_a_newer_good_snapshot_replaces_the_held_one() {
    let fw = Firewall::new(&[], NoStore).unwrap();
    assert!(fw.install(&snapshot(5)).unwrap());
    assert!(!fw.install(&snapshot(5)).unwrap());
    assert!(!fw.install(&snapshot(4)).unwrap());
    let mut bad = snapshot(6);
    bad.bans = vec![ban("x", Kind::Ip, "nope", Surface::Global, Effect::Ban)];
    assert!(fw.install(&bad).is_err());
    let mut other = snapshot(6);
    other.normalization = 2;
    assert!(fw.install(&other).is_err());
    let mut twice = snapshot(6);
    twice.limits = vec![send_limit(), send_limit()];
    assert!(fw.install(&twice).is_err());
    let h = fw.health();
    assert!(h.loaded);
    assert_eq!(h.version, 5);
    assert!(fw.install(&snapshot(6)).unwrap());
    assert_eq!(fw.health().version, 6);
}

#[test]
fn a_replacement_takes_any_version_but_never_a_bad_one() {
    let fw = Firewall::new(&[], NoStore).unwrap();
    fw.install(&snapshot(9)).unwrap();
    fw.replace(&snapshot(3)).unwrap();
    assert_eq!(fw.health().version, 3);
    let mut bad = snapshot(10);
    bad.normalization = 2;
    assert!(fw.replace(&bad).is_err());
    assert_eq!(fw.health().version, 3);
    assert!(fw.install(&snapshot(4)).unwrap());
}

#[test]
fn a_bad_limit_is_refused() {
    let bad = [
        window(
            Surface::Global,
            "send",
            Kind::Nick,
            10,
            &[(1, LimitAction::Refuse)],
        ),
        window(
            Surface::Chat,
            "Send",
            Kind::Nick,
            10,
            &[(1, LimitAction::Refuse)],
        ),
        window(
            Surface::Chat,
            "a:b",
            Kind::Nick,
            10,
            &[(1, LimitAction::Refuse)],
        ),
        window(
            Surface::Chat,
            "",
            Kind::Nick,
            10,
            &[(1, LimitAction::Refuse)],
        ),
        window(
            Surface::Chat,
            "send",
            Kind::Unspecified,
            10,
            &[(1, LimitAction::Refuse)],
        ),
        window(
            Surface::Chat,
            "send",
            Kind::Nick,
            0,
            &[(1, LimitAction::Refuse)],
        ),
        window(Surface::Chat, "send", Kind::Nick, 10, &[]),
        window(
            Surface::Chat,
            "send",
            Kind::Nick,
            10,
            &[(2, LimitAction::Refuse), (2, LimitAction::Kick)],
        ),
        window(
            Surface::Chat,
            "send",
            Kind::Nick,
            10,
            &[(2, LimitAction::Unspecified)],
        ),
    ];
    for r in bad {
        assert!(
            Firewall::new(std::slice::from_ref(&r), NoStore).is_err(),
            "{r:?}"
        );
    }
}

#[test]
fn a_local_window_opens_again_once_it_has_passed() {
    let l = Local::default();
    let t0 = Instant::now();
    let w = Duration::from_secs(10);
    assert_eq!(l.add_at("k", 1, w, t0), 1);
    assert_eq!(l.add_at("k", 1, w, t0 + Duration::from_secs(9)), 2);
    assert_eq!(
        l.left_at("k", w, t0 + Duration::from_secs(9)),
        Duration::from_secs(1)
    );
    assert_eq!(l.add_at("k", 1, w, t0 + w), 1);
    assert_eq!(l.add_at("unseen", 0, w, t0), 0);
    assert_eq!(l.len(), 1);
}

fn headers(pairs: &[(&'static str, &[u8])]) -> HeaderMap {
    let mut h = HeaderMap::new();
    for (k, v) in pairs {
        h.append(*k, http::HeaderValue::from_bytes(v).unwrap());
    }
    h
}

#[test]
fn the_client_is_counted_from_the_right() {
    let h = headers(&[("x-forwarded-for", b"6.6.6.6, 203.0.113.9, 10.0.0.2")]);
    assert_eq!(client_ip(&h, 1), Some("10.0.0.2".parse().unwrap()));
    assert_eq!(client_ip(&h, 2), Some("203.0.113.9".parse().unwrap()));
    assert_eq!(client_ip(&h, 4), None);
    assert_eq!(client_ip(&h, 0), None);

    let h = headers(&[
        ("x-forwarded-for", b"6.6.6.6"),
        ("x-forwarded-for", b"162.158.1.2"),
        ("cf-connecting-ip", b"1.1.1.1"),
    ]);
    assert_eq!(client_ip(&h, 1), Some("1.1.1.1".parse().unwrap()));
    let h = headers(&[
        ("x-forwarded-for", b"162.158.1.2, 203.0.113.9"),
        ("cf-connecting-ip", b"1.1.1.1"),
    ]);
    assert_eq!(client_ip(&h, 1), Some("203.0.113.9".parse().unwrap()));
    let h = headers(&[("x-forwarded-for", b"\xff\xfe, ::ffff:203.0.113.9")]);
    assert_eq!(client_ip(&h, 1), Some("203.0.113.9".parse().unwrap()));
    let h = headers(&[
        ("x-forwarded-for", b"162.158.1.2"),
        ("cf-connecting-ip", b"junk"),
    ]);
    assert_eq!(client_ip(&h, 1), None);
}

#[test]
fn the_published_fixture_installs() {
    let s: FirewallSnapshot = json::from_str(include_str!(
        "../../kbve-proto/tests/fixtures/firewall_snapshot.json"
    ))
    .unwrap();
    let fw = Firewall::new(&[], NoStore).unwrap();
    assert!(fw.install(&s).unwrap());
    let h = fw.health();
    assert_eq!((h.bans, h.words), (s.bans.len(), s.words.len()));
    let rules = fw.rules().unwrap();
    let at: Timestamp = "2026-12-01T00:00:00Z".parse().unwrap();
    let ip = [subject(Kind::Ip, "203.0.113.77")];
    assert_eq!(
        rules.bans.effect(&ip, Surface::Forum, at).unwrap().effect,
        Effect::Mute as i32
    );
    let user = [subject(Kind::User, "5f1c2b3a-0d4e-4f6a-8b7c-9d0e1f2a3b4c")];
    assert!(rules.bans.effect(&user, Surface::Chat, at).is_some());
    let later: Timestamp = "2026-12-05T08:00:00Z".parse().unwrap();
    assert!(rules.bans.effect(&user, Surface::Chat, later).is_none());
    assert!(fw.limit(Surface::Chat, "send", Kind::Nick).is_some());
    assert!(fw.limit(Surface::Bbs, "connect", Kind::Ip).is_none());
}

fn api_lookup(key: Kind, refused_only: bool) -> FirewallLimitRule {
    let mut r = window(Surface::Api, "lookup", key, 60, &[(2, LimitAction::Refuse)]);
    r.count_refused_only = refused_only;
    r
}

fn api(subjects: Vec<FirewallSubject>) -> FirewallCheckRequest {
    FirewallCheckRequest {
        surface: Surface::Api as i32,
        subjects,
        limits: vec!["lookup".into()],
        ..Default::default()
    }
}

#[tokio::test]
async fn a_subject_that_is_not_one_is_still_counted() {
    let fw = Firewall::new(&[api_lookup(Kind::ApiKey, true)], NoStore).unwrap();
    let long = "k".repeat(65);
    for value in ["a.b", long.as_str(), "", "a b"] {
        fw.refused(&api(vec![subject(Kind::ApiKey, value)])).await;
    }
    let r = fw.check(&api(vec![subject(Kind::ApiKey, "x/y")])).await;
    assert_eq!(verdict(&r), (V::Refuse, Cause::Limit));
    let fine = api(vec![subject(Kind::ApiKey, "good_key")]);
    assert_eq!(verdict(&fw.check(&fine).await), (V::Allow, Cause::None));
    let nobody = api(vec![subject(Kind::Nick, "bob")]);
    assert_eq!(verdict(&fw.check(&nobody).await), (V::Allow, Cause::None));
}

#[tokio::test]
async fn an_ipv6_host_is_counted_by_its_64() {
    let fw = Firewall::new(&[api_lookup(Kind::Ip, false)], NoStore).unwrap();
    let from = |ip: &str| api(vec![subject(Kind::Ip, ip)]);
    assert_eq!(
        verdict(&fw.check(&from("2001:db8:0:1::1")).await),
        (V::Allow, Cause::None)
    );
    assert_eq!(
        verdict(&fw.check(&from("2001:db8:0:1::2")).await),
        (V::Allow, Cause::None)
    );
    let r = fw.check(&from("2001:db8:0:1:ffff:ffff:ffff:ffff")).await;
    assert_eq!(verdict(&r), (V::Refuse, Cause::Limit));
    assert_eq!(
        verdict(&fw.check(&from("2001:db8:0:2::1")).await),
        (V::Allow, Cause::None)
    );
    assert_eq!(
        verdict(&fw.check(&from("10.0.0.1")).await),
        (V::Allow, Cause::None)
    );
    assert_eq!(
        verdict(&fw.check(&from("10.0.0.2")).await),
        (V::Allow, Cause::None)
    );
}

#[tokio::test]
async fn reading_a_refused_only_limit_leaves_no_count_behind() {
    let store = Flaky::default();
    let fw = Firewall::new(&[api_lookup(Kind::Ip, true)], &store).unwrap();
    for i in 0..20 {
        let r = fw
            .check(&api(vec![subject(Kind::Ip, &format!("198.51.100.{i}"))]))
            .await;
        assert_eq!(verdict(&r), (V::Allow, Cause::None));
    }
    assert!(store.counts.lock().unwrap().is_empty());
}

#[test]
fn a_concurrent_limit_is_not_counted_as_a_window() {
    let mut c = window(
        Surface::Bbs,
        "connect",
        Kind::Ip,
        0,
        &[(4, LimitAction::Refuse)],
    );
    c.kind = FirewallLimitKind::Concurrent as i32;
    let fw = Firewall::new(&[c], NoStore).unwrap();
    assert!(fw.limit(Surface::Bbs, "connect", Kind::Ip).is_none());
}

#[test]
fn the_local_counter_is_bounded_and_overflow_over_counts() {
    let l = Local::with_capacity(8);
    let t0 = Instant::now();
    let w = Duration::from_secs(60);
    for i in 0..20_000 {
        l.add_at(&format!("k{i}"), 1, w, t0);
    }
    assert!(l.len() <= 8 + 4096, "{}", l.len());
    assert_eq!(l.add_at("k0", 1, w, t0), 2);
    let late = "a key seen only after the cap";
    let first = l.add_at(late, 1, w, t0);
    assert!(l.add_at(late, 1, w, t0) > first);
    let later = t0 + w + Duration::from_secs(2);
    l.add_at("fresh", 1, w, later);
    assert!(
        l.len() <= 8,
        "expired keys are pruned once due: {}",
        l.len()
    );
}

#[test]
fn age_counts_from_the_last_snapshot_seen_not_the_last_change() {
    let fw = Firewall::new(&[], NoStore).unwrap();
    assert_eq!(fw.health().age, None);
    fw.install(&snapshot(1)).unwrap();
    std::thread::sleep(Duration::from_millis(40));
    assert!(fw.health().age.unwrap() >= Duration::from_millis(40));
    fw.install(&snapshot(1)).unwrap();
    assert!(fw.health().age.unwrap() < Duration::from_millis(40));
    std::thread::sleep(Duration::from_millis(40));
    fw.install(&snapshot(0)).unwrap();
    assert!(fw.health().age.unwrap() >= Duration::from_millis(40));
}

#[test]
fn a_nick_too_long_once_lowered_is_not_one() {
    assert_eq!(canonical(Kind::Nick, &"\u{130}".repeat(40)), None);
    assert!(canonical(Kind::Nick, &"\u{130}".repeat(32)).is_some());
    assert_eq!(shieldwall::Net::of("10.1.2.3".parse().unwrap(), 40).len, 32);
}
