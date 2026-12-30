//! A snapshot's bans, looked up as `firewall.ban_effect` does.

use std::collections::{BTreeSet, HashMap};
use std::net::IpAddr;

use jiff::Timestamp;
use kbve_proto::kbve::platform::v1::{
    FirewallBanEffect, FirewallBanEntry, FirewallBanNotice, FirewallSubject, FirewallSubjectKind,
    FirewallSurface,
};

use crate::subject::{Net, bits, canonical};

#[derive(Debug, thiserror::Error)]
#[error("ban {id}: {why}")]
pub struct Error {
    pub id: String,
    pub why: &'static str,
}

struct Entry {
    surface: FirewallSurface,
    effect: FirewallBanEffect,
    public_reason: Option<String>,
    expires_at: Option<Timestamp>,
    expires_text: Option<String>,
}

impl Entry {
    fn in_force(&self, surface: FirewallSurface, now: Timestamp) -> bool {
        (self.surface == FirewallSurface::Global || self.surface == surface)
            && self.expires_at.is_none_or(|t| t > now)
    }

    /// Stronger first: BAN, MUTE, HIDE, then the longest.
    fn key(&self) -> (u8, std::cmp::Reverse<Timestamp>) {
        let rank = match self.effect {
            FirewallBanEffect::Ban => 0,
            FirewallBanEffect::Mute => 1,
            _ => 2,
        };
        (
            rank,
            std::cmp::Reverse(self.expires_at.unwrap_or(Timestamp::MAX)),
        )
    }

    fn notice(&self) -> FirewallBanNotice {
        FirewallBanNotice {
            surface: self.surface as i32,
            effect: self.effect as i32,
            public_reason: self.public_reason.clone(),
            expires_at: self.expires_text.clone(),
        }
    }
}

#[derive(Default)]
pub struct Bans {
    by_subject: HashMap<(FirewallSubjectKind, String), Vec<Entry>>,
    by_net: HashMap<Net, Vec<Entry>>,
    /// The prefix lengths banned, longest first, per family.
    v4_lens: Vec<u8>,
    v6_lens: Vec<u8>,
    len: usize,
}

impl Bans {
    /// Refuses the whole list on one bad entry, so a reader keeps its last good one.
    pub fn new(entries: &[FirewallBanEntry]) -> Result<Self, Error> {
        let mut out = Self::default();
        let mut v4 = BTreeSet::new();
        let mut v6 = BTreeSet::new();
        for e in entries {
            let bad = |why| Error {
                id: e.id.clone(),
                why,
            };
            let subject = e.subject.as_ref().ok_or_else(|| bad("no subject"))?;
            let kind = FirewallSubjectKind::try_from(subject.kind)
                .ok()
                .filter(|k| *k != FirewallSubjectKind::Unspecified)
                .ok_or_else(|| bad("unknown subject kind"))?;
            let surface = FirewallSurface::try_from(e.surface)
                .ok()
                .filter(|s| *s != FirewallSurface::Unspecified)
                .ok_or_else(|| bad("unknown surface"))?;
            let effect = FirewallBanEffect::try_from(e.effect)
                .ok()
                .filter(|s| *s != FirewallBanEffect::Unspecified)
                .ok_or_else(|| bad("unknown effect"))?;
            let expires_at = e
                .expires_at
                .as_deref()
                .map(|t| {
                    t.parse::<Timestamp>()
                        .map_err(|_| bad("expires_at is not RFC 3339"))
                })
                .transpose()?;
            let entry = Entry {
                surface,
                effect,
                public_reason: e.public_reason.clone(),
                expires_at,
                expires_text: e.expires_at.clone(),
            };
            if kind == FirewallSubjectKind::Ip {
                if surface != FirewallSurface::Global {
                    return Err(bad("an address ban is global"));
                }
                let net = Net::parse(&subject.value).ok_or_else(|| bad("not an address"))?;
                if net.addr.is_ipv4() { &mut v4 } else { &mut v6 }.insert(net.len);
                out.by_net.entry(net).or_default().push(entry);
            } else {
                let canon = canonical(kind, &subject.value)
                    .ok_or_else(|| bad("not a subject of its kind"))?;
                out.by_subject.entry((kind, canon)).or_default().push(entry);
            }
            out.len += 1;
        }
        out.v4_lens = v4.into_iter().rev().collect();
        out.v6_lens = v6.into_iter().rev().collect();
        Ok(out)
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The strongest ban in force on any of `subjects` for `surface`, global
    /// ones included; an address matches a ban on any range holding it. A
    /// subject that is not one of its kind matches nothing.
    pub fn effect(
        &self,
        subjects: &[FirewallSubject],
        surface: FirewallSurface,
        now: Timestamp,
    ) -> Option<FirewallBanNotice> {
        let mut best: Option<&Entry> = None;
        for s in subjects {
            let Ok(kind) = FirewallSubjectKind::try_from(s.kind) else {
                continue;
            };
            if kind == FirewallSubjectKind::Ip {
                let Some(net) = Net::parse(&s.value) else {
                    continue;
                };
                for &len in self.lens(net.addr) {
                    if len <= net.len {
                        pick(
                            &mut best,
                            self.by_net.get(&Net::of(net.addr, len)),
                            surface,
                            now,
                        );
                    }
                }
            } else if let Some(canon) = canonical(kind, &s.value) {
                pick(&mut best, self.by_subject.get(&(kind, canon)), surface, now);
            }
        }
        best.map(Entry::notice)
    }

    fn lens(&self, a: IpAddr) -> &[u8] {
        debug_assert!(bits(a) == 32 || bits(a) == 128);
        if a.is_ipv4() {
            &self.v4_lens
        } else {
            &self.v6_lens
        }
    }
}

fn pick<'a>(
    best: &mut Option<&'a Entry>,
    list: Option<&'a Vec<Entry>>,
    surface: FirewallSurface,
    now: Timestamp,
) {
    for e in list.into_iter().flatten() {
        if e.in_force(surface, now) && best.is_none_or(|b| e.key() < b.key()) {
            *best = Some(e);
        }
    }
}
