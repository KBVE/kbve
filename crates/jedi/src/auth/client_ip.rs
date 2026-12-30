//! The client's address behind Cloudflare and the gateway.

use std::net::IpAddr;
use std::str::FromStr;

use axum::http::HeaderMap;

/// <https://www.cloudflare.com/ips/>, the only peers whose
/// `CF-Connecting-IP` is believed.
const CLOUDFLARE_V4: &[(u32, u32)] = &[
    (0xADF5_3000, 20), // 173.245.48.0
    (0x6715_F400, 22), // 103.21.244.0
    (0x6716_C800, 22), // 103.22.200.0
    (0x671F_0400, 22), // 103.31.4.0
    (0x8D65_4000, 18), // 141.101.64.0
    (0x6CA2_C000, 18), // 108.162.192.0
    (0xBE5D_F000, 20), // 190.93.240.0
    (0xBC72_6000, 20), // 188.114.96.0
    (0xC5EA_F000, 22), // 197.234.240.0
    (0xC629_8000, 17), // 198.41.128.0
    (0xA29E_0000, 15), // 162.158.0.0
    (0x6810_0000, 13), // 104.16.0.0
    (0x6818_0000, 14), // 104.24.0.0
    (0xAC40_0000, 13), // 172.64.0.0
    (0x8300_4800, 22), // 131.0.72.0
];
const CLOUDFLARE_V6: &[(u128, u32)] = &[
    (0x2400_cb00 << 96, 32),
    (0x2606_4700 << 96, 32),
    (0x2803_f800 << 96, 32),
    (0x2405_b500 << 96, 32),
    (0x2405_8100 << 96, 32),
    (0x2a06_98c0 << 96, 29),
    (0x2c0f_f248 << 96, 32),
];

pub fn is_cloudflare(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let a = u32::from(v4);
            CLOUDFLARE_V4
                .iter()
                .any(|&(net, len)| a >> (32 - len) == net >> (32 - len))
        }
        IpAddr::V6(v6) => {
            let a = u128::from(v6);
            CLOUDFLARE_V6
                .iter()
                .any(|&(net, len)| a >> (128 - len) == net >> (128 - len))
        }
    }
}

/// The gateway's load balancer is reachable without Cloudflare, so every
/// header a client sends is forgeable except the peer address the gateway
/// appends last to `X-Forwarded-For`. `CF-Connecting-IP` counts only when
/// that peer is Cloudflare; otherwise the peer is the client.
pub fn extract_client_ip(headers: &HeaderMap) -> Option<IpAddr> {
    let peer = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|h| h.to_str().ok())
        .flat_map(|v| v.split(','))
        .next_back()
        .and_then(|s| IpAddr::from_str(s.trim()).ok())?
        .to_canonical();
    if !is_cloudflare(peer) {
        return Some(peer);
    }
    headers
        .get("cf-connecting-ip")
        .and_then(|h| h.to_str().ok())
        .and_then(|v| IpAddr::from_str(v.trim()).ok())
        .map(|ip| ip.to_canonical())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(*k, v.parse().unwrap());
        }
        h
    }

    #[test]
    fn cloudflare_is_believed_only_as_the_peer() {
        let h = headers(&[
            ("cf-connecting-ip", "1.1.1.1"),
            ("x-forwarded-for", "9.9.9.9, 162.158.1.2"),
            ("x-real-ip", "3.3.3.3"),
        ]);
        assert_eq!(extract_client_ip(&h), Some("1.1.1.1".parse().unwrap()));

        let h = headers(&[
            ("cf-connecting-ip", "1.1.1.1"),
            ("x-forwarded-for", "2.2.2.2, 203.0.113.9"),
            ("x-real-ip", "3.3.3.3"),
        ]);
        assert_eq!(extract_client_ip(&h), Some("203.0.113.9".parse().unwrap()));

        let h = headers(&[
            ("cf-connecting-ip", "garbage"),
            ("x-forwarded-for", "2a06:98c1::1"),
        ]);
        assert_eq!(extract_client_ip(&h), None);

        let h = headers(&[("cf-connecting-ip", "1.1.1.1"), ("x-real-ip", "3.3.3.3")]);
        assert_eq!(extract_client_ip(&h), None);
        assert_eq!(extract_client_ip(&HeaderMap::new()), None);
    }

    #[test]
    fn a_mapped_ipv4_peer_is_its_ipv4_address() {
        let h = headers(&[
            ("cf-connecting-ip", "1.1.1.1"),
            ("x-forwarded-for", "::ffff:162.158.1.2"),
        ]);
        assert_eq!(extract_client_ip(&h), Some("1.1.1.1".parse().unwrap()));
        let h = headers(&[("x-forwarded-for", "::ffff:203.0.113.9")]);
        assert_eq!(extract_client_ip(&h), Some("203.0.113.9".parse().unwrap()));
    }

    #[test]
    fn cloudflare_ranges_match_their_edges() {
        for ip in [
            "173.245.48.0",
            "173.245.63.255",
            "104.27.255.255",
            "131.0.75.1",
            "2606:4700::1",
            "2a06:98c7:ffff::1",
        ] {
            assert!(is_cloudflare(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "173.245.64.0",
            "104.28.0.0",
            "10.0.0.1",
            "2a06:98b0::1",
            "::1",
        ] {
            assert!(!is_cloudflare(ip.parse().unwrap()), "{ip}");
        }
    }
}
