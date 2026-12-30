use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::json;

use crate::state::AppState;
use crate::vote::is_missing;

#[derive(Deserialize)]
struct VoteHook {
    webhook_url: Option<String>,
    secret: String,
    kind: String,
    name: String,
    voter_id: Option<String>,
    month_votes: i64,
}

const DISCORD_HOSTS: [&str; 4] = [
    "discord.com",
    "discordapp.com",
    "ptb.discord.com",
    "canary.discord.com",
];

/// Spawned after a vote has been answered, so a slow or dead hook never
/// holds up the voter.
pub async fn after_vote(state: Arc<AppState>, listing_id: String, user_id: String) {
    let Some(ballot) = &state.ballot else {
        return;
    };
    let hook = match ballot
        .rpc_rows::<VoteHook>(
            "service_vote_hook",
            json!({ "p_listing_id": listing_id, "p_user_id": user_id }),
        )
        .await
    {
        Ok(rows) => rows.into_iter().next(),
        Err(e) => {
            if is_missing(&e) {
                tracing::debug!("service_vote_hook missing: {}", e);
            } else {
                tracing::warn!("service_vote_hook failed: {}", e);
            }
            return;
        }
    };
    let Some(hook) = hook else { return };
    let Some(url) = hook.webhook_url.as_deref() else {
        return;
    };
    let status = match deliver(url, &hook, &listing_id).await {
        Ok(s) => s,
        Err(e) => {
            tracing::info!(listing = listing_id, "vote hook not delivered: {}", e);
            0
        }
    };
    if let Err(e) = ballot
        .rpc_scalar(
            "service_hook_result",
            json!({ "p_listing_id": listing_id, "p_status": status }),
        )
        .await
    {
        tracing::warn!("service_hook_result failed: {}", e);
    }
}

/// An error is logged, so it never names the address, which may hold a token.
async fn deliver(url: &str, hook: &VoteHook, listing_id: &str) -> Result<i16, String> {
    let url = target(url)?;
    let addr = pinned(&url).await?;
    send(url, addr, hook, listing_id).await
}

async fn send(
    url: reqwest::Url,
    addr: SocketAddr,
    hook: &VoteHook,
    listing_id: &str,
) -> Result<i16, String> {
    let host = url.host_str().ok_or("no host")?.to_string();
    let voter = hook.voter_id.as_deref().unwrap_or_default();
    let discord =
        DISCORD_HOSTS.contains(&host.as_str()) && url.path().starts_with("/api/webhooks/");
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .resolve(&host, addr)
        .build()
        .map_err(|e| format!("hook client: {}", e.without_url()))?;
    let request = if discord {
        client.post(url).json(&json!({
            "content": format!(
                "<@{voter}> voted for **{}** on discord.sh ({} this month)",
                hook.name, hook.month_votes
            ),
            "allowed_mentions": { "parse": [] },
        }))
    } else {
        client
            .post(url)
            .header("Authorization", &hook.secret)
            .json(&json!({
                "type": "vote",
                "listing_id": listing_id,
                "kind": hook.kind,
                "user": voter,
                "month_votes": hook.month_votes,
                "at": rfc3339(SystemTime::now()),
            }))
    };
    let response = request
        .send()
        .await
        .map_err(|e| format!("hook send: {}", e.without_url()))?;
    Ok(i16::try_from(response.status().as_u16()).unwrap_or(0))
}

/// https and a host, nothing else: a hook carries the listing's secret.
pub fn target(url: &str) -> Result<reqwest::Url, String> {
    let url = jedi::supabase::ensure_https(url).map_err(|_| "not an https URL")?;
    if url.host_str().is_none_or(str::is_empty) {
        return Err("no host".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("credentials in the URL".into());
    }
    Ok(url)
}

/// Every address the host resolves to must be public, and the one checked
/// is the one connected to, so a second lookup cannot answer differently.
async fn pinned(url: &reqwest::Url) -> Result<SocketAddr, String> {
    let port = url.port_or_known_default().unwrap_or(443);
    let host = url.host_str().ok_or("no host")?;
    let literal = host.trim_start_matches('[').trim_end_matches(']');
    let addrs: Vec<SocketAddr> = match literal.parse::<IpAddr>() {
        Ok(ip) => vec![SocketAddr::new(ip, port)],
        Err(_) => tokio::net::lookup_host((host, port))
            .await
            .map_err(|e| format!("resolve: {e}"))?
            .collect(),
    };
    if addrs.iter().any(|a| !is_global(a.ip())) {
        return Err("not a public address".into());
    }
    addrs
        .into_iter()
        .next()
        .ok_or_else(|| "resolved to nothing".into())
}

pub fn is_global(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_global_v4(v4),
        IpAddr::V6(v6) => is_global_v6(v6),
    }
}

fn in_v4(ip: Ipv4Addr, net: [u8; 4], bits: u32) -> bool {
    let mask = u32::MAX.checked_shl(32 - bits).unwrap_or(0);
    u32::from(ip) & mask == u32::from(Ipv4Addr::from(net)) & mask
}

fn is_global_v4(ip: Ipv4Addr) -> bool {
    const BLOCKED: [([u8; 4], u32); 15] = [
        ([0, 0, 0, 0], 8),
        ([10, 0, 0, 0], 8),
        ([100, 64, 0, 0], 10),
        ([127, 0, 0, 0], 8),
        ([169, 254, 0, 0], 16),
        ([172, 16, 0, 0], 12),
        ([192, 0, 0, 0], 24),
        ([192, 0, 2, 0], 24),
        ([192, 88, 99, 0], 24),
        ([192, 168, 0, 0], 16),
        ([198, 18, 0, 0], 15),
        ([198, 51, 100, 0], 24),
        ([203, 0, 113, 0], 24),
        ([224, 0, 0, 0], 4),
        ([240, 0, 0, 0], 4),
    ];
    !BLOCKED.iter().any(|(net, bits)| in_v4(ip, *net, *bits))
}

fn in_v6(ip: Ipv6Addr, net: Ipv6Addr, bits: u32) -> bool {
    let mask = u128::MAX.checked_shl(128 - bits).unwrap_or(0);
    u128::from(ip) & mask == u128::from(net) & mask
}

/// Only global unicast (2000::/3) passes, less the parts of it that are
/// documentation or tunnel an IPv4 address that may itself be private.
fn is_global_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_global_v4(v4);
    }
    let net = |s: &str| s.parse::<Ipv6Addr>().unwrap_or(Ipv6Addr::UNSPECIFIED);
    in_v6(ip, net("2000::"), 3)
        && !in_v6(ip, net("2001::"), 23)
        && !in_v6(ip, net("2001:db8::"), 32)
        && !in_v6(ip, net("2002::"), 16)
        && !in_v6(ip, net("3fff::"), 20)
}

/// UTC, to the second; chrono is not worth a dependency for one timestamp.
fn rfc3339(at: SystemTime) -> String {
    let secs = at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn private_and_special_addresses_are_not_global() {
        for s in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "192.0.2.1",
            "198.18.0.1",
            "::1",
            "::",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "ff02::1",
            "2001:db8::1",
            "2002:7f00:1::",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "64:ff9b::a00:1",
        ] {
            assert!(!is_global(ip(s)), "{s}");
        }
    }

    #[test]
    fn public_addresses_are_global() {
        for s in [
            "1.1.1.1",
            "8.8.8.8",
            "162.159.135.232",
            "2606:4700::6810:84e5",
            "::ffff:8.8.8.8",
        ] {
            assert!(is_global(ip(s)), "{s}");
        }
    }

    #[tokio::test]
    async fn a_hook_to_a_private_address_is_refused() {
        for url in [
            "https://127.0.0.1/hook",
            "https://10.0.0.5/hook",
            "https://[::1]/hook",
            "https://169.254.169.254/latest/meta-data",
            "https://localhost/hook",
        ] {
            let parsed = target(url).unwrap();
            assert!(pinned(&parsed).await.is_err(), "{url}");
        }
    }

    #[tokio::test]
    async fn a_public_literal_is_pinned_to_itself() {
        let parsed = target("https://1.1.1.1:8443/hook").unwrap();
        assert_eq!(
            pinned(&parsed).await.unwrap(),
            "1.1.1.1:8443".parse().unwrap()
        );
    }

    #[test]
    fn only_https_with_a_host_is_a_target() {
        assert!(target("http://example.com/hook").is_err());
        assert!(target("https://user:pw@example.com/hook").is_err());
        assert!(target("ftp://example.com").is_err());
        assert!(target("https://example.com/hook").is_ok());
    }

    #[tokio::test]
    async fn an_error_does_not_carry_the_address() {
        const FAKE_TOKEN: &str = "not-a-real-token";
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        // Accepts and hangs up, so the request fails after it connects.
        tokio::spawn(async move { while listener.accept().await.is_ok() {} });

        let hook = VoteHook {
            webhook_url: None,
            secret: "s".into(),
            kind: "server".into(),
            name: "Our Guild".into(),
            voter_id: None,
            month_votes: 1,
        };
        let address = format!("http://receiver.test:{}/{FAKE_TOKEN}", addr.port());
        let sent = send(address.parse().unwrap(), addr, &hook, "l1")
            .await
            .unwrap_err();
        assert!(sent.starts_with("hook send: "), "{sent}");

        let mut errors = vec![sent];
        for url in [
            address.as_str(),
            "https://receiver.invalid/not-a-real-token",
            "https://127.0.0.1/not-a-real-token",
            "https://user:not-a-real-token@receiver.test/",
            "https://receiver.test:bad/not-a-real-token",
        ] {
            errors.push(deliver(url, &hook, "l1").await.unwrap_err());
        }
        for error in errors {
            for part in [FAKE_TOKEN, "receiver", "127.0.0.1"] {
                assert!(!error.contains(part), "{error}");
            }
        }
    }

    #[tokio::test]
    async fn a_hook_refused_by_the_guard_is_recorded_as_status_0() {
        use crate::testkit::{LISTING, called, mock, ok};
        let (state, calls) = mock(|function, _| match function {
            "service_vote_hook" => ok(json!([{
                "webhook_url": "https://127.0.0.1/hook", "secret": "s", "kind": "server",
                "name": "Our Guild", "voter_id": "123", "month_votes": 4
            }])),
            _ => ok(serde_json::Value::Null),
        })
        .await;
        after_vote(Arc::new(state), LISTING.into(), "u1".into()).await;
        assert_eq!(
            called(&calls, "service_hook_result"),
            vec![json!({"p_listing_id": LISTING, "p_status": 0})]
        );
    }

    #[test]
    fn timestamps_are_rfc3339_utc() {
        assert_eq!(rfc3339(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        let at = UNIX_EPOCH + Duration::from_secs(1_793_361_600);
        assert_eq!(rfc3339(at), "2026-10-30T12:00:00Z");
    }
}
