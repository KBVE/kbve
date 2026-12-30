//! The one spelling of a subject, as `firewall.canonical_subject` writes it.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use kbve_proto::kbve::platform::v1::FirewallSubjectKind;

/// An address or range: the network address and its prefix length.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Net {
    pub addr: IpAddr,
    pub len: u8,
}

impl Net {
    /// `a.b.c.d`, `a.b.c.d/n` or the IPv6 forms; a mapped IPv4 address is IPv4.
    pub fn parse(s: &str) -> Option<Self> {
        let (addr, len) = match s.split_once('/') {
            Some((a, l)) if !l.is_empty() && l.bytes().all(|b| b.is_ascii_digit()) => {
                (a.parse::<IpAddr>().ok()?, Some(l.parse::<u8>().ok()?))
            }
            Some(_) => return None,
            None => (s.parse::<IpAddr>().ok()?, None),
        };
        let max = bits(addr);
        let len = len.unwrap_or(max);
        if len > max {
            return None;
        }
        let (addr, len) = match addr {
            IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
                Some(v4) if len >= 96 => (IpAddr::V4(v4), len - 96),
                _ => (addr, len),
            },
            v4 => (v4, len),
        };
        Some(Self::of(addr, len))
    }

    /// `addr` with the bits past `len` cleared.
    /// `len` past the address width is the whole address.
    pub fn of(addr: IpAddr, len: u8) -> Self {
        let len = len.min(bits(addr));
        let addr = match addr {
            IpAddr::V4(a) => IpAddr::V4(Ipv4Addr::from(
                u32::from(a) & u32::MAX.checked_shl(32 - len as u32).unwrap_or(0),
            )),
            IpAddr::V6(a) => IpAddr::V6(Ipv6Addr::from(
                u128::from(a) & u128::MAX.checked_shl(128 - len as u32).unwrap_or(0),
            )),
        };
        Self { addr, len }
    }

    pub fn is_host(&self) -> bool {
        self.len == bits(self.addr)
    }
}

impl std::fmt::Display for Net {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.is_host() {
            write!(f, "{}", self.addr)
        } else {
            write!(f, "{}/{}", self.addr, self.len)
        }
    }
}

pub(crate) fn bits(a: IpAddr) -> u8 {
    if a.is_ipv4() { 32 } else { 128 }
}

/// `None` when `value` is not a subject of that kind.
pub fn canonical(kind: FirewallSubjectKind, value: &str) -> Option<String> {
    match kind {
        FirewallSubjectKind::User | FirewallSubjectKind::Minecraft => uuid(value),
        FirewallSubjectKind::Ip => Net::parse(value).map(|n| n.to_string()),
        FirewallSubjectKind::Steam | FirewallSubjectKind::Discord => {
            let ok = matches!(value.as_bytes().first(), Some(b'1'..=b'9'))
                && value.len() <= 20
                && value.bytes().all(|b| b.is_ascii_digit())
                && (value.len() < 20 || value <= "18446744073709551615");
            ok.then(|| value.to_owned())
        }
        FirewallSubjectKind::Nick => {
            let lower = value.to_lowercase();
            let ok = (1..=64).contains(&value.chars().count())
                && lower.chars().count() <= 64
                && !value
                    .chars()
                    .any(|c| c.is_whitespace() || matches!(c, ',' | '*' | '?' | '!' | '@'));
            ok.then_some(lower)
        }
        FirewallSubjectKind::ApiKey => {
            let ok = (1..=64).contains(&value.len())
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
            ok.then(|| value.to_owned())
        }
        FirewallSubjectKind::Unspecified => None,
    }
}

/// Postgres' uuid input: optional braces, hyphens after any group of four.
fn uuid(value: &str) -> Option<String> {
    let v = value
        .strip_prefix('{')
        .and_then(|v| v.strip_suffix('}'))
        .unwrap_or(value);
    let mut hex = String::with_capacity(32);
    let mut run = 0;
    for c in v.chars() {
        if c == '-' {
            if run == 0 || !hex.len().is_multiple_of(4) || hex.len() == 32 {
                return None;
            }
            run = 0;
        } else if c.is_ascii_hexdigit() && hex.len() < 32 {
            hex.push(c.to_ascii_lowercase());
            run += 1;
        } else {
            return None;
        }
    }
    if hex.len() != 32 || v.ends_with('-') {
        return None;
    }
    Some(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

/// The lowercase name a key or metric label carries, e.g. `chat`.
pub fn surface_name(s: kbve_proto::kbve::platform::v1::FirewallSurface) -> &'static str {
    use kbve_proto::kbve::platform::v1::FirewallSurface as S;
    match s {
        S::Unspecified => "unspecified",
        S::Global => "global",
        S::Chat => "chat",
        S::Forum => "forum",
        S::Bbs => "bbs",
        S::Mail => "mail",
        S::Rareicon => "rareicon",
        S::Minecraft => "minecraft",
        S::Discordsh => "discordsh",
        S::Profile => "profile",
        S::Api => "api",
        S::Wallet => "wallet",
    }
}

pub fn kind_name(k: FirewallSubjectKind) -> &'static str {
    match k {
        FirewallSubjectKind::Unspecified => "unspecified",
        FirewallSubjectKind::User => "user",
        FirewallSubjectKind::Ip => "ip",
        FirewallSubjectKind::Steam => "steam",
        FirewallSubjectKind::Discord => "discord",
        FirewallSubjectKind::Minecraft => "minecraft",
        FirewallSubjectKind::ApiKey => "api_key",
        FirewallSubjectKind::Nick => "nick",
    }
}
