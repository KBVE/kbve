//! Whether traffic leaves through the tunnel. The gluetun firewall is what
//! blocks a leak; this notices one.

use std::net::{IpAddr, UdpSocket};
use std::time::Duration;

/// The longest an unsure or bad answer from the outside goes unasked again, and
/// the shortest gap between two questions.
pub const RETRY_SECS: u64 = 900;

pub fn http_client() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_default()
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Route {
    Tunnel(IpAddr),
    /// Out through the pod's own interface.
    Exposed(IpAddr),
    Down,
    /// No pod address to compare with, so nothing to judge by.
    Unknown,
}

impl Route {
    pub fn ok(self) -> bool {
        matches!(self, Self::Tunnel(_) | Self::Unknown)
    }
}

/// Connecting a UDP socket sends nothing: the kernel only picks the route, and
/// with it the source address.
fn source_toward(bind: &str, dest: &str) -> Option<IpAddr> {
    let s = UdpSocket::bind(bind).ok()?;
    s.connect(dest).ok()?;
    Some(s.local_addr().ok()?.ip())
}

pub fn classify(v4: Option<IpAddr>, v6: Option<IpAddr>, pod_ips: &[IpAddr]) -> Route {
    if pod_ips.is_empty() {
        return Route::Unknown;
    }
    if let Some(ip) = [v4, v6].into_iter().flatten().find(|i| pod_ips.contains(i)) {
        return Route::Exposed(ip);
    }
    match v4 {
        Some(ip) if !ip.is_loopback() && !ip.is_unspecified() => Route::Tunnel(ip),
        _ => Route::Down,
    }
}

pub fn read_route(pod_ips: &[IpAddr]) -> Route {
    classify(
        source_toward("0.0.0.0:0", "1.1.1.1:53"),
        source_toward("[::]:0", "[2606:4700:4700::1111]:53"),
        pod_ips,
    )
}

/// A tunnel restarting looks the same as one that is gone, for a moment.
pub async fn settled_route(pod_ips: &[IpAddr]) -> Route {
    let route = read_route(pod_ips);
    if route.ok() {
        return route;
    }
    tokio::time::sleep(Duration::from_secs(3)).await;
    read_route(pod_ips)
}

pub fn is_vpn_ip(ip: IpAddr, node_ips: &[IpAddr]) -> bool {
    if node_ips.contains(&ip) {
        return false;
    }
    match ip {
        IpAddr::V4(v4) => {
            !(v4.is_private() || v4.is_loopback() || v4.is_link_local() || v4.is_unspecified())
        }
        IpAddr::V6(v6) => {
            let octets = v6.octets();
            let is_unique_local = octets[0] & 0xfe == 0xfc;
            let is_link_local = octets[0] == 0xfe && octets[1] & 0xc0 == 0x80;
            !(v6.is_loopback() || v6.is_unspecified() || is_unique_local || is_link_local)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outside {
    Confirmed(IpAddr),
    Leak(IpAddr),
    Unverified,
}

async fn probe_ip(url: &str) -> Option<IpAddr> {
    let body = http_client()
        .get(url)
        .send()
        .await
        .ok()?
        .text()
        .await
        .ok()?;
    body.trim().parse().ok()
}

/// Asks the first site that answers which address it sees.
pub async fn ask_outside(urls: &[String], node_ips: &[IpAddr]) -> Outside {
    for url in urls {
        if let Some(ip) = probe_ip(url).await {
            return if is_vpn_ip(ip, node_ips) {
                Outside::Confirmed(ip)
            } else {
                Outside::Leak(ip)
            };
        }
    }
    Outside::Unverified
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Exit {
    pub public_ip: IpAddr,
    #[serde(default)]
    pub country: String,
    #[serde(default)]
    pub city: String,
}

/// What gluetun already knows about its own exit, over loopback.
pub async fn gluetun_exit(url: &str) -> Option<Exit> {
    let body = http_client()
        .get(format!("{url}/v1/publicip/ip"))
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .text()
        .await
        .ok()?;
    serde_json::from_str(&body).ok()
}

pub async fn preflight(cfg: &crate::config::Config) -> anyhow::Result<IpAddr> {
    let mut route = read_route(&cfg.pod_ips);
    for _ in 0..60 {
        if route.ok() {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        route = read_route(&cfg.pod_ips);
    }
    if !route.ok() {
        anyhow::bail!(
            "traffic does not leave through the vpn tunnel ({route:?}); refusing to start"
        );
    }
    for attempt in 0..5u32 {
        match ask_outside(&cfg.vpn_check_urls, &cfg.node_ips).await {
            Outside::Confirmed(ip) => return Ok(ip),
            Outside::Leak(ip) => {
                anyhow::bail!("egress ip {ip} is not the vpn's; refusing to start")
            }
            Outside::Unverified => {
                tracing::warn!(
                    attempt,
                    "vpn preflight: no check endpoint reachable; retrying"
                );
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        }
    }
    anyhow::bail!("vpn preflight failed: no check endpoint reachable after retries")
}

/// Judges the route on every pass, and asks the outside when the tunnel has
/// come back or `interval` has gone by, never twice within `RETRY_SECS`.
#[derive(Debug)]
pub struct Watch {
    interval: u64,
    route_ok: bool,
    leak: bool,
    streak: u32,
    asked: u64,
    due: u64,
}

impl Watch {
    /// Preflight has just asked.
    pub fn started(now: u64, interval: u64) -> Self {
        let interval = interval.max(RETRY_SECS);
        Self {
            interval,
            route_ok: true,
            leak: false,
            streak: 0,
            asked: now,
            due: now + interval,
        }
    }

    pub fn ok(&self) -> bool {
        self.route_ok && !self.leak
    }

    pub fn streak(&self) -> u32 {
        self.streak
    }

    pub fn saw_route(&mut self, route: Route, now: u64) {
        if route.ok() && !self.route_ok {
            self.due = now.max(self.asked + RETRY_SECS);
        }
        self.route_ok = route.ok();
    }

    pub fn should_ask(&self, now: u64) -> bool {
        self.route_ok && now >= self.due
    }

    pub fn heard(&mut self, answer: Outside, now: u64) {
        self.asked = now;
        match answer {
            Outside::Confirmed(_) => {
                self.leak = false;
                self.streak = 0;
                self.due = now + self.interval;
            }
            Outside::Leak(_) => {
                self.leak = true;
                self.due = now + RETRY_SECS;
            }
            Outside::Unverified => {
                self.streak = self.streak.saturating_add(1);
                self.due = now + RETRY_SECS;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    const DAY: u64 = 86400;

    #[test]
    fn the_route_is_judged_by_its_source_address() {
        let pod = [ip("10.244.0.199"), ip("fd00::9")];
        let tun = Some(ip("10.2.0.2"));
        assert_eq!(classify(tun, None, &pod), Route::Tunnel(ip("10.2.0.2")));
        assert_eq!(
            classify(Some(pod[0]), None, &pod),
            Route::Exposed(pod[0]),
            "the pod's own interface is not the tunnel"
        );
        assert_eq!(classify(tun, Some(pod[1]), &pod), Route::Exposed(pod[1]));
        assert_eq!(classify(None, None, &pod), Route::Down);
        assert_eq!(classify(tun, None, &[]), Route::Unknown);
    }

    #[test]
    fn this_machine_reads_as_exposed_to_itself() {
        let Some(own) = source_toward("0.0.0.0:0", "1.1.1.1:53") else {
            return;
        };
        assert_eq!(read_route(&[own]), Route::Exposed(own));
    }

    #[test]
    fn the_nodes_own_address_is_not_the_vpn() {
        let node = ip("142.0.2.74");
        assert!(is_vpn_ip(node, &[]));
        assert!(!is_vpn_ip(node, &[node]));
    }

    #[test]
    fn only_public_addresses_are_the_vpn() {
        for private in [
            "127.0.0.1",
            "10.0.0.5",
            "192.168.1.2",
            "172.16.0.1",
            "fc00::1",
            "fe80::1",
        ] {
            assert!(!is_vpn_ip(ip(private), &[]), "{private}");
        }
        for public in ["203.0.113.7", "2606:4700::1111"] {
            assert!(is_vpn_ip(ip(public), &[]), "{public}");
        }
    }

    #[test]
    fn a_steady_tunnel_asks_once_a_day() {
        let mut w = Watch::started(0, DAY);
        let mut asked = 0;
        for now in (60..=7 * DAY).step_by(60) {
            w.saw_route(Route::Tunnel(ip("10.2.0.2")), now);
            if w.should_ask(now) {
                asked += 1;
                w.heard(Outside::Confirmed(ip("203.0.113.7")), now);
            }
            assert!(w.ok());
        }
        assert_eq!(asked, 7);
    }

    #[test]
    fn a_flapping_tunnel_cannot_flood() {
        let mut w = Watch::started(0, DAY);
        let mut asked = 0;
        for (i, now) in (60..=3600).step_by(60).enumerate() {
            let route = if i % 2 == 0 {
                Route::Down
            } else {
                Route::Tunnel(ip("10.2.0.2"))
            };
            w.saw_route(route, now);
            if w.should_ask(now) {
                asked += 1;
                w.heard(Outside::Unverified, now);
            }
            assert_eq!(w.ok(), route.ok());
        }
        assert!(asked <= 4, "{asked} in an hour");
    }

    #[test]
    fn an_exposed_route_stops_at_once_and_a_returning_tunnel_is_verified() {
        let mut w = Watch::started(0, DAY);
        w.saw_route(Route::Exposed(ip("10.244.0.199")), 5000);
        assert!(!w.ok());
        assert!(!w.should_ask(5000), "no question goes out while exposed");
        w.saw_route(Route::Tunnel(ip("10.2.0.2")), 5060);
        assert!(w.should_ask(5060));
        w.heard(Outside::Confirmed(ip("203.0.113.7")), 5060);
        assert!(w.ok() && !w.should_ask(5120));
    }

    #[test]
    fn a_leak_holds_until_the_outside_confirms_the_vpn() {
        let mut w = Watch::started(0, DAY);
        w.heard(Outside::Leak(ip("142.0.2.74")), 100);
        assert!(!w.ok());
        w.heard(Outside::Unverified, 100 + RETRY_SECS);
        assert!(!w.ok(), "silence does not clear a leak");
        w.heard(Outside::Confirmed(ip("203.0.113.7")), 100 + 2 * RETRY_SECS);
        assert!(w.ok());
    }

    #[test]
    fn silence_alone_never_pauses() {
        let mut w = Watch::started(0, DAY);
        for n in 1..=9 {
            w.heard(Outside::Unverified, n * RETRY_SECS);
            assert!(w.ok());
        }
        assert_eq!(w.streak(), 9);
    }

    #[test]
    fn gluetuns_answer_is_read() {
        let body = r#"{"public_ip":"203.0.113.7","region":"Hesse","country":"Germany","city":"Frankfurt","organization":"x"}"#;
        let e: Exit = serde_json::from_str(body).unwrap();
        assert_eq!(
            (e.public_ip, e.city.as_str()),
            (ip("203.0.113.7"), "Frankfurt")
        );
        assert!(serde_json::from_str::<Exit>(r#"{"public_ip":""}"#).is_err());
    }
}
