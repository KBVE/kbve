//! The `firewall` schema read at one instant, as a `FirewallSnapshot`.

use kbve_proto::kbve::platform::v1::{
    FirewallBanEffect, FirewallBanEntry, FirewallLimitAction, FirewallLimitKind, FirewallLimitRule,
    FirewallLimitStep, FirewallMatchKind, FirewallSnapshot, FirewallSubject, FirewallSubjectKind,
    FirewallSurface, FirewallWordAction, FirewallWordCategory, FirewallWordRule,
};
use tokio_postgres::{Client, IsolationLevel};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database: {0}")]
    Db(#[from] tokio_postgres::Error),
    #[error("{what} {value:?} has no proto name")]
    Unnamed { what: &'static str, value: String },
    #[error("limit {0} has a window or max past u32")]
    Range(String),
    #[error(transparent)]
    Rules(#[from] shieldwall::firewall::Error),
}

pub struct WordRow {
    pub id: String,
    pub pattern: String,
    pub match_kind: String,
    pub category: String,
    pub action: String,
    pub surfaces: Vec<String>,
    pub exceptions: Vec<String>,
}

pub struct BanRow {
    pub id: String,
    pub subject_kind: String,
    pub subject: String,
    pub surface: String,
    pub effect: String,
    pub public_reason: Option<String>,
    pub expires_at: Option<String>,
}

pub struct LimitRow {
    pub surface: String,
    pub name: String,
    pub key_kind: String,
    pub kind: String,
    pub window_secs: i32,
    pub count_refused_only: bool,
    pub steps: Vec<(i32, String)>,
}

pub struct Rows {
    pub version: i64,
    pub generated_at: String,
    pub words: Vec<WordRow>,
    pub bans: Vec<BanRow>,
    pub limits: Vec<LimitRow>,
}

const UTC: &str = r#"'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'"#;

/// The current version alone, to tell whether a read is due.
pub async fn version(db: &Client) -> Result<i64, Error> {
    Ok(db
        .query_one("SELECT version FROM firewall.state", &[])
        .await?
        .get(0))
}

/// Every table in one read-only transaction, so the version and the rows agree.
pub async fn read(db: &mut Client) -> Result<Rows, Error> {
    let tx = db
        .build_transaction()
        .isolation_level(IsolationLevel::RepeatableRead)
        .read_only(true)
        .start()
        .await?;
    let head = tx
        .query_one(
            &format!(
                "SELECT version, to_char(now() AT TIME ZONE 'UTC', {UTC}) FROM firewall.state"
            ),
            &[],
        )
        .await?;
    let words = tx
        .query(
            "SELECT id::text, pattern, match_kind::text, category::text, action::text,
                    surfaces::text[], exceptions
               FROM firewall.words WHERE active ORDER BY id",
            &[],
        )
        .await?
        .into_iter()
        .map(|r| WordRow {
            id: r.get(0),
            pattern: r.get(1),
            match_kind: r.get(2),
            category: r.get(3),
            action: r.get(4),
            surfaces: r.get(5),
            exceptions: r.get(6),
        })
        .collect();
    let bans = tx
        .query(
            &format!(
                "SELECT id::text, subject_kind::text, subject, surface::text, effect::text,
                        public_reason, to_char(expires_at AT TIME ZONE 'UTC', {UTC})
                   FROM firewall.bans
                  WHERE revoked_at IS NULL AND (expires_at IS NULL OR expires_at > now())
                  ORDER BY id"
            ),
            &[],
        )
        .await?
        .into_iter()
        .map(|r| BanRow {
            id: r.get(0),
            subject_kind: r.get(1),
            subject: r.get(2),
            surface: r.get(3),
            effect: r.get(4),
            public_reason: r.get(5),
            expires_at: r.get(6),
        })
        .collect();
    let limits = tx
        .query(
            "SELECT l.surface::text, l.name, l.key_kind::text, l.kind::text, l.window_secs,
                    l.count_refused_only,
                    array_agg(s.max ORDER BY s.max), array_agg(s.action::text ORDER BY s.max)
               FROM firewall.limits l
               JOIN firewall.limit_steps s USING (surface, name, key_kind)
              GROUP BY 1, 2, 3, 4, 5, 6
              ORDER BY 1, 2, 3",
            &[],
        )
        .await?
        .into_iter()
        .map(|r| {
            let max: Vec<i32> = r.get(6);
            let action: Vec<String> = r.get(7);
            LimitRow {
                surface: r.get(0),
                name: r.get(1),
                key_kind: r.get(2),
                kind: r.get(3),
                window_secs: r.get(4),
                count_refused_only: r.get(5),
                steps: max.into_iter().zip(action).collect(),
            }
        })
        .collect();
    let rows = Rows {
        version: head.get(0),
        generated_at: head.get(1),
        words,
        bans,
        limits,
    };
    tx.commit().await?;
    Ok(rows)
}

/// The SQL spelling is the proto name without its prefix, lowercased.
fn named<T>(
    what: &'static str,
    prefix: &str,
    value: &str,
    from: fn(&str) -> Option<T>,
) -> Result<T, Error> {
    from(&format!("{prefix}{}", value.to_ascii_uppercase())).ok_or_else(|| Error::Unnamed {
        what,
        value: value.to_owned(),
    })
}

fn surface(v: &str) -> Result<i32, Error> {
    Ok(named(
        "surface",
        "FIREWALL_SURFACE_",
        v,
        FirewallSurface::from_str_name,
    )? as i32)
}

fn subject_kind(v: &str) -> Result<i32, Error> {
    Ok(named(
        "subject kind",
        "FIREWALL_SUBJECT_KIND_",
        v,
        FirewallSubjectKind::from_str_name,
    )? as i32)
}

/// The rows as a snapshot, refused unless every service could build it.
pub fn build(rows: Rows) -> Result<FirewallSnapshot, Error> {
    let mut words = Vec::with_capacity(rows.words.len());
    for w in rows.words {
        words.push(FirewallWordRule {
            id: w.id,
            pattern: w.pattern,
            match_kind: named(
                "match kind",
                "FIREWALL_MATCH_KIND_",
                &w.match_kind,
                FirewallMatchKind::from_str_name,
            )? as i32,
            category: named(
                "word category",
                "FIREWALL_WORD_CATEGORY_",
                &w.category,
                FirewallWordCategory::from_str_name,
            )? as i32,
            action: named(
                "word action",
                "FIREWALL_WORD_ACTION_",
                &w.action,
                FirewallWordAction::from_str_name,
            )? as i32,
            surfaces: w
                .surfaces
                .iter()
                .map(|s| surface(s))
                .collect::<Result<_, _>>()?,
            exceptions: w.exceptions,
        });
    }
    let mut bans = Vec::with_capacity(rows.bans.len());
    for b in rows.bans {
        bans.push(FirewallBanEntry {
            id: b.id,
            subject: Some(FirewallSubject {
                kind: subject_kind(&b.subject_kind)?,
                value: b.subject,
            }),
            surface: surface(&b.surface)?,
            effect: named(
                "ban effect",
                "FIREWALL_BAN_EFFECT_",
                &b.effect,
                FirewallBanEffect::from_str_name,
            )? as i32,
            public_reason: b.public_reason,
            expires_at: b.expires_at,
        });
    }
    let mut limits = Vec::with_capacity(rows.limits.len());
    for l in rows.limits {
        let label = format!("{}/{}/{}", l.surface, l.name, l.key_kind);
        let range = || Error::Range(label.clone());
        let mut steps = Vec::with_capacity(l.steps.len());
        for (max, action) in &l.steps {
            steps.push(FirewallLimitStep {
                max: u32::try_from(*max).map_err(|_| range())?,
                action: named(
                    "limit action",
                    "FIREWALL_LIMIT_ACTION_",
                    action,
                    FirewallLimitAction::from_str_name,
                )? as i32,
            });
        }
        limits.push(FirewallLimitRule {
            surface: surface(&l.surface)?,
            name: l.name,
            key: subject_kind(&l.key_kind)?,
            kind: named(
                "limit kind",
                "FIREWALL_LIMIT_KIND_",
                &l.kind,
                FirewallLimitKind::from_str_name,
            )? as i32,
            window_secs: u32::try_from(l.window_secs).map_err(|_| range())?,
            steps,
            count_refused_only: l.count_refused_only,
        });
    }
    let snapshot = FirewallSnapshot {
        version: u64::try_from(rows.version).unwrap_or(0),
        generated_at: rows.generated_at,
        normalization: shieldwall::NORMALIZATION,
        bans,
        words,
        limits,
    };
    shieldwall::Rules::new(&snapshot)?;
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(pattern: &str, kind: &str) -> WordRow {
        WordRow {
            id: format!("w-{pattern}"),
            pattern: pattern.into(),
            match_kind: kind.into(),
            category: "profanity".into(),
            action: "block".into(),
            surfaces: vec!["chat".into(), "profile".into()],
            exceptions: vec![],
        }
    }

    fn rows() -> Rows {
        Rows {
            version: 7,
            generated_at: "2026-12-05T10:00:00.000000Z".into(),
            words: vec![
                word("badthing", "substring"),
                WordRow {
                    category: "link".into(),
                    surfaces: vec!["chat".into()],
                    ..word(r"://|www\.", "regex")
                },
            ],
            bans: vec![BanRow {
                id: "b1".into(),
                subject_kind: "api_key".into(),
                subject: "abc_DEF-1".into(),
                surface: "global".into(),
                effect: "mute".into(),
                public_reason: Some("spam".into()),
                expires_at: Some("2027-01-01T00:00:00.000000Z".into()),
            }],
            limits: vec![LimitRow {
                surface: "chat".into(),
                name: "send".into(),
                key_kind: "nick".into(),
                kind: "window".into(),
                window_secs: 10,
                count_refused_only: false,
                steps: vec![(10, "throttle".into()), (30, "kick".into())],
            }],
        }
    }

    #[test]
    fn every_sql_spelling_reads_as_its_proto_name() {
        let s = build(rows()).unwrap();
        assert_eq!(s.version, 7);
        assert_eq!(s.normalization, shieldwall::NORMALIZATION);
        assert_eq!(s.words[0].match_kind, FirewallMatchKind::Substring as i32);
        assert_eq!(s.words[1].category, FirewallWordCategory::Link as i32);
        assert_eq!(
            s.words[0].surfaces,
            [
                FirewallSurface::Chat as i32,
                FirewallSurface::Profile as i32
            ]
        );
        let b = &s.bans[0];
        assert_eq!(
            b.subject.as_ref().unwrap().kind,
            FirewallSubjectKind::ApiKey as i32
        );
        assert_eq!(b.surface, FirewallSurface::Global as i32);
        assert_eq!(b.effect, FirewallBanEffect::Mute as i32);
        let l = &s.limits[0];
        assert_eq!(l.key, FirewallSubjectKind::Nick as i32);
        assert_eq!(l.kind, FirewallLimitKind::Window as i32);
        assert_eq!(
            l.steps
                .iter()
                .map(|s| (s.max, s.action))
                .collect::<Vec<_>>(),
            [
                (10, FirewallLimitAction::Throttle as i32),
                (30, FirewallLimitAction::Kick as i32)
            ]
        );
    }

    #[test]
    fn a_value_with_no_proto_name_refuses_the_snapshot() {
        let mut r = rows();
        r.bans[0].effect = "shadow".into();
        assert!(matches!(
            build(r),
            Err(Error::Unnamed {
                what: "ban effect",
                ..
            })
        ));
    }

    #[test]
    fn a_rule_no_service_could_build_refuses_the_snapshot() {
        let mut r = rows();
        r.words.push(word("(?=x)", "regex"));
        assert!(matches!(build(r), Err(Error::Rules(_))));
        let mut r = rows();
        r.limits[0].steps.reverse();
        assert!(matches!(build(r), Err(Error::Rules(_))));
    }

    #[test]
    fn a_negative_window_is_refused_not_wrapped() {
        let mut r = rows();
        r.limits[0].window_secs = -1;
        assert!(matches!(build(r), Err(Error::Range(_))));
    }
}

/// Runs only with `KBVE_FW_TEST_PG_URL` set: a database at the firewall
/// migrations, logged in as `firewall_publisher`.
#[cfg(test)]
mod db {
    use super::*;

    #[tokio::test]
    async fn the_publisher_role_reads_a_snapshot_every_service_builds() {
        let Ok(url) = std::env::var("KBVE_FW_TEST_PG_URL") else {
            return;
        };
        let (mut db, conn) = tokio_postgres::connect(&url, tokio_postgres::NoTls)
            .await
            .unwrap();
        tokio::spawn(conn);
        let v = version(&db).await.unwrap();
        let rows = read(&mut db).await.unwrap();
        assert_eq!(rows.version, v);
        assert!(rows.generated_at.ends_with('Z'), "{}", rows.generated_at);
        let s = build(rows).unwrap();
        assert!(!s.words.is_empty());
        assert!(!s.limits.is_empty());
        assert!(
            s.limits.iter().all(|l| !l.steps.is_empty()),
            "a limit with no steps is left out, so the service default holds"
        );
    }
}
