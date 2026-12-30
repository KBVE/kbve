//! The last good snapshot, and one check of a request against it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use jiff::Timestamp;
use kbve_proto::kbve::platform::v1::{
    FirewallBanEffect, FirewallCause, FirewallCheckRequest, FirewallCheckResult, FirewallLimitRule,
    FirewallSnapshot, FirewallSubject, FirewallSubjectKind, FirewallSurface, FirewallVerdict,
    FirewallWordAction,
};
use sha2::{Digest, Sha256};

use crate::bans::{self, Bans};
use crate::filter::{self, Filter};
use crate::limit::{self, Counter, Limit, Limiter, Verdict};
use crate::normalize::normalize;
use crate::subject::{Net, canonical};

/// The limit name kept for the same text sent again.
pub const REPEAT: &str = "repeat";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Filter(#[from] filter::Error),
    #[error(transparent)]
    Ban(#[from] bans::Error),
    #[error(transparent)]
    Limit(#[from] limit::Error),
    #[error("limit {0} is listed twice")]
    DuplicateLimit(String),
}

type LimitKey = (FirewallSurface, String, FirewallSubjectKind);

/// One snapshot, built.
pub struct Rules {
    pub version: u64,
    pub generated_at: String,
    pub filter: Filter,
    pub bans: Bans,
    pub words: usize,
    limits: HashMap<LimitKey, Limit>,
}

impl Rules {
    pub fn new(s: &FirewallSnapshot) -> Result<Self, Error> {
        Ok(Self {
            version: s.version,
            generated_at: s.generated_at.clone(),
            filter: Filter::from_snapshot(s)?,
            bans: Bans::new(&s.bans)?,
            words: s.words.len(),
            limits: limits(&s.limits)?,
        })
    }
}

fn limits(rules: &[FirewallLimitRule]) -> Result<HashMap<LimitKey, Limit>, Error> {
    let mut out = HashMap::new();
    for r in rules {
        let Some(l) = Limit::new(r)? else { continue };
        let key = (l.surface, l.name.clone(), l.key);
        let label = format!("{}/{}", l.surface.as_str_name(), l.name);
        if out.insert(key, l).is_some() {
            return Err(Error::DuplicateLimit(label));
        }
    }
    Ok(out)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Health {
    pub loaded: bool,
    pub version: u64,
    pub age: Option<Duration>,
    pub words: usize,
    pub bans: usize,
}

const VERDICTS: usize = 5;
const SURFACES: usize = 12;

pub struct Firewall<C> {
    rules: RwLock<Option<Arc<Rules>>>,
    defaults: HashMap<LimitKey, Limit>,
    limiter: Limiter<C>,
    verdicts: [[AtomicU64; VERDICTS]; SURFACES],
    /// When a snapshot at least as new as the held one was last seen.
    confirmed: Mutex<Option<Instant>>,
}

impl<C: Counter> Firewall<C> {
    /// `defaults` are the limits the service compiles in; a snapshot's limit of
    /// the same (surface, name, key) overrides one.
    pub fn new(defaults: &[FirewallLimitRule], counter: C) -> Result<Self, Error> {
        Ok(Self {
            rules: RwLock::new(None),
            defaults: limits(defaults)?,
            limiter: Limiter::new(counter),
            verdicts: Default::default(),
            confirmed: Mutex::new(None),
        })
    }

    /// Takes `s` if it is newer than the one held and builds; otherwise the
    /// held one stays. `Ok(false)` when it was not newer.
    pub fn install(&self, s: &FirewallSnapshot) -> Result<bool, Error> {
        if let Some(r) = self.rules()
            && r.version >= s.version
        {
            if r.version == s.version {
                self.confirm();
            }
            return Ok(false);
        }
        let built = Arc::new(Rules::new(s)?);
        let mut held = self.rules.write().unwrap_or_else(|p| p.into_inner());
        if held.as_ref().is_some_and(|r| r.version >= built.version) {
            return Ok(false);
        }
        *held = Some(built);
        drop(held);
        self.confirm();
        Ok(true)
    }

    /// Takes `s` whatever its version, for a reader that changes where its
    /// snapshots come from and so how they are numbered.
    pub fn replace(&self, s: &FirewallSnapshot) -> Result<(), Error> {
        let built = Arc::new(Rules::new(s)?);
        *self.rules.write().unwrap_or_else(|p| p.into_inner()) = Some(built);
        self.confirm();
        Ok(())
    }

    fn confirm(&self) {
        *self.confirmed.lock().unwrap_or_else(|p| p.into_inner()) = Some(Instant::now());
    }

    pub fn rules(&self) -> Option<Arc<Rules>> {
        self.rules.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub fn health(&self) -> Health {
        match self.rules() {
            None => Health::default(),
            Some(r) => Health {
                loaded: true,
                version: r.version,
                age: self
                    .confirmed
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .map(|t| t.elapsed()),
                words: r.words,
                bans: r.bans.len(),
            },
        }
    }

    /// Checks decided so far, per surface and verdict.
    pub fn verdicts(&self) -> impl Iterator<Item = (FirewallSurface, FirewallVerdict, u64)> + '_ {
        self.verdicts.iter().enumerate().flat_map(|(s, row)| {
            row.iter().enumerate().filter_map(move |(v, n)| {
                let n = n.load(Ordering::Relaxed);
                (n > 0).then(|| {
                    (
                        FirewallSurface::try_from(s as i32).unwrap_or_default(),
                        FirewallVerdict::try_from(v as i32).unwrap_or_default(),
                        n,
                    )
                })
            })
        })
    }

    /// The limit `surface`/`name` keyed on `key`, from the snapshot or else
    /// the service's default.
    pub fn limit(
        &self,
        surface: FirewallSurface,
        name: &str,
        key: FirewallSubjectKind,
    ) -> Option<Limit> {
        let k = (surface, name.to_owned(), key);
        self.rules()
            .and_then(|r| r.limits.get(&k).cloned())
            .or_else(|| self.defaults.get(&k).cloned())
    }

    /// Bans, then each limit as listed, then the text; the first refusal
    /// answers. Without a snapshot only the default limits apply, so a
    /// service gates its readiness on [`Self::health`].
    pub async fn check(&self, req: &FirewallCheckRequest) -> FirewallCheckResult {
        let out = self.decide(req).await;
        let s = usize::try_from(req.surface)
            .ok()
            .filter(|&s| s < SURFACES)
            .unwrap_or(0);
        let v = usize::try_from(out.verdict)
            .ok()
            .filter(|&v| v < VERDICTS)
            .unwrap_or(0);
        self.verdicts[s][v].fetch_add(1, Ordering::Relaxed);
        out
    }

    async fn decide(&self, req: &FirewallCheckRequest) -> FirewallCheckResult {
        let surface = FirewallSurface::try_from(req.surface).unwrap_or_default();
        let rules = self.rules();
        let mut out = FirewallCheckResult {
            verdict: FirewallVerdict::Allow as i32,
            cause: FirewallCause::None as i32,
            snapshot_version: rules.as_ref().map_or(0, |r| r.version),
            ..Default::default()
        };
        let refuse = |mut out: FirewallCheckResult, v: FirewallVerdict, c: FirewallCause| {
            out.verdict = v as i32;
            out.cause = c as i32;
            out
        };

        if let Some(r) = &rules
            && let Some(notice) = r.bans.effect(&req.subjects, surface, Timestamp::now())
        {
            let effect = notice.effect;
            out.ban = Some(notice);
            if effect == FirewallBanEffect::Ban as i32
                || (effect == FirewallBanEffect::Mute as i32 && req.write)
            {
                return refuse(out, FirewallVerdict::Refuse, FirewallCause::Ban);
            }
        }

        let text = req.text.as_deref().map(normalize);
        for name in &req.limits {
            let repeat = name == REPEAT;
            let cause = if repeat {
                FirewallCause::Repeat
            } else {
                FirewallCause::Limit
            };
            let digest = match (&text, repeat) {
                (Some(t), true) => Some(digest(if t.joined.is_empty() {
                    &t.folded
                } else {
                    &t.joined
                })),
                (None, true) => continue,
                _ => None,
            };
            for kind in limit_keys() {
                let Some(limit) = self.limit(surface, name, kind) else {
                    continue;
                };
                let Some(subject) = limit_subject(kind, &req.subjects) else {
                    continue;
                };
                let subject = match &digest {
                    Some(d) => format!("{subject}:{d}"),
                    None => subject,
                };
                match self.limiter.hit(&limit, &subject).await {
                    Verdict::Allow => {}
                    Verdict::Throttle(d) => {
                        out.retry_after_ms = Some(millis(d));
                        return refuse(out, FirewallVerdict::Throttle, cause);
                    }
                    Verdict::Refuse(d) => {
                        out.retry_after_ms = Some(millis(d));
                        return refuse(out, FirewallVerdict::Refuse, cause);
                    }
                    Verdict::Kick => return refuse(out, FirewallVerdict::Kick, cause),
                }
            }
        }

        if let (Some(r), Some(t)) = (&rules, req.text.as_deref()) {
            let o = r.filter.check(surface, t);
            out.flagged = o.flagged;
            if let Some(c) = o.category {
                out.word_category = c as i32;
            }
            out.text = o.text;
            if o.action == Some(FirewallWordAction::Block) {
                return refuse(out, FirewallVerdict::Refuse, FirewallCause::Word);
            }
        }
        out
    }

    /// Counts one refused event against each `count_refused_only` limit named.
    pub async fn refused(&self, req: &FirewallCheckRequest) {
        let surface = FirewallSurface::try_from(req.surface).unwrap_or_default();
        for name in &req.limits {
            for kind in limit_keys() {
                let Some(limit) = self.limit(surface, name, kind).filter(|l| l.refused_only) else {
                    continue;
                };
                if let Some(subject) = limit_subject(kind, &req.subjects) {
                    self.limiter.refused(&limit, &subject).await;
                }
            }
        }
    }
}

/// What a limit keyed on `kind` counts: `None` only when no subject of that
/// kind came. A value that is not one is counted under one name no canonical
/// subject has, and an IPv6 address under its /64, the least a host is given.
fn limit_subject(kind: FirewallSubjectKind, subjects: &[FirewallSubject]) -> Option<String> {
    let mut of_kind = subjects.iter().filter(|s| s.kind == kind as i32).peekable();
    of_kind.peek()?;
    let found = of_kind.find_map(|s| {
        if kind == FirewallSubjectKind::Ip {
            let n = Net::parse(&s.value)?;
            Some(
                if n.addr.is_ipv6() {
                    Net::of(n.addr, n.len.min(64))
                } else {
                    n
                }
                .to_string(),
            )
        } else {
            canonical(kind, &s.value)
        }
    });
    Some(found.unwrap_or_else(|| INVALID.to_owned()))
}

const INVALID: &str = "!invalid";

fn limit_keys() -> impl Iterator<Item = FirewallSubjectKind> {
    (1..).map_while(|k| FirewallSubjectKind::try_from(k).ok())
}

fn millis(d: Duration) -> u32 {
    d.as_millis().min(u32::MAX as u128) as u32
}

/// Same on every replica and build, unlike `std`'s hasher.
fn digest(s: &str) -> String {
    Sha256::digest(s.as_bytes())[..12]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
