//! The client's address behind Cloudflare and our own proxies.

use std::net::IpAddr;

use http::HeaderMap;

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

/// `trusted_hops` is how many proxies of ours each append the address that
/// connected to them to `X-Forwarded-For`; only those entries are not
/// forgeable, whatever bytes a client put before them. The outermost one's peer is the client, unless it is Cloudflare,
/// whose `CF-Connecting-IP` is then believed. 0 hops, or fewer entries than
/// hops, gives `None`: the caller has only the socket peer.
pub fn client_ip(headers: &HeaderMap, trusted_hops: usize) -> Option<IpAddr> {
    if trusted_hops == 0 {
        return None;
    }
    let entries: Vec<&[u8]> = headers
        .get_all("x-forwarded-for")
        .iter()
        .flat_map(|h| h.as_bytes().split(|&b| b == b','))
        .collect();
    let peer = entries
        .iter()
        .rev()
        .nth(trusted_hops - 1)
        .and_then(|b| std::str::from_utf8(b).ok())
        .and_then(|s| s.trim().parse::<IpAddr>().ok())?
        .to_canonical();
    if !is_cloudflare(peer) {
        return Some(peer);
    }
    headers
        .get("cf-connecting-ip")
        .and_then(|h| h.to_str().ok())
        .and_then(|v| v.trim().parse::<IpAddr>().ok())
        .map(|ip| ip.to_canonical())
}
