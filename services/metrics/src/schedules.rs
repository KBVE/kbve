//! Part of `met triage`: one GitLab issue per pipeline schedule that is refused without a job,
//! fails in one or stops producing pipelines, closed when the schedule works again.

use jiff::{Timestamp, ToSpan, tz::TimeZone};
use kbve_cron::Cron;
use serde::Deserialize;

use crate::config::TriageConfig;
use crate::mask::{WITHHELD, shown};
use crate::standing::{self, Problem, Standing, Verdict, inline};
use crate::triage::{self, GitLab, one_line, sanitize_sample, signature_fingerprint};

/// GitLab starts scheduled pipelines late under load.
const GRACE_HOURS: i64 = 3;
/// GitLab updates a schedule each time it runs, seen 6 and 10 minutes after the due time.
/// Any other update is an edit.
const OWN_UPDATE_SECONDS: i64 = 30 * 60;
const BROKEN: &str = "type::bug,priority::high,area::ci";
const CHECK: &str = "type::chore,priority::medium,area::ci";
const TITLE_DESCRIPTION_MAX: usize = 120;

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Schedule {
    pub id: u64,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub cron: Option<String>,
    #[serde(default)]
    pub cron_timezone: Option<String>,
    pub active: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// The newest pipeline a schedule started.
#[derive(Debug, Clone)]
pub(crate) struct Latest {
    pub id: u64,
    pub created_at: Timestamp,
    pub web_url: String,
    pub outcome: Outcome,
}

#[derive(Debug, Clone)]
pub(crate) enum Outcome {
    /// Also when only jobs that are allowed to fail did.
    Passed,
    /// GitLab's reason, when it failed without a job.
    Refused(String),
    Failed(Failure),
    /// Still going or canceled, so it proves nothing. Holds the newest finished one before it.
    Unsettled(Option<Box<Latest>>),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Failure {
    /// First to fail first. Empty when GitLab names none.
    pub jobs: Vec<FailedJob>,
    /// `None` when nothing that failed has a log, as a trigger has none.
    pub log: Option<JobLog>,
    /// Finished pipelines since one passed, this one included.
    pub red: usize,
    pub red_since: Timestamp,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct JobLog {
    pub job: String,
    /// Its last lines, already masked. `None` when they could not be read.
    pub lines: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FailedJob {
    pub name: String,
    pub url: String,
    pub reason: Option<String>,
    pub finished_at: Option<Timestamp>,
}

impl Latest {
    fn settled(&self) -> Option<&Latest> {
        match &self.outcome {
            Outcome::Unsettled(behind) => behind.as_deref(),
            _ => Some(self),
        }
    }
}

impl Failure {
    /// Changes with the jobs and GitLab's reasons, and each time the red streak doubles, so a
    /// schedule that keeps failing is noted on ever more rarely.
    fn id(&self) -> String {
        let mut jobs: Vec<String> = self
            .jobs
            .iter()
            .map(|j| format!("{}\t{}", j.name, j.reason.as_deref().unwrap_or("")))
            .collect();
        jobs.sort();
        let doubled = self.red.max(1).ilog2();
        signature_fingerprint("failed", &format!("{}\n{doubled}", jobs.join("\n")))
    }

    /// A retried job fails later than its pipeline began.
    fn at(&self) -> Option<Timestamp> {
        self.jobs.iter().filter_map(|j| j.finished_at).max()
    }

    fn report(&self, pipeline: &Latest) -> String {
        let link = |j: &FailedJob| {
            let reason = j.reason.as_deref().map_or_else(String::new, |r| {
                format!(" ({})", inline(&shown(r)).replace('_', " "))
            });
            format!(
                "- [{}]({}){reason}\n",
                inline(&shown(&j.name)),
                inline(&j.url)
            )
        };
        let named = match self.jobs.as_slice() {
            [] => "GitLab names no failed job in it.\n".to_string(),
            jobs => format!(
                "What failed in it:\n\n{}",
                jobs.iter().map(link).collect::<String>()
            ),
        };
        let streak = match self.red {
            0 | 1 => String::new(),
            n => format!(
                "\nNone of its last {n} finished pipelines passed, the first of them from {}.\n",
                minute(self.red_since)
            ),
        };
        let log = self.log.as_ref().map_or_else(String::new, |log| {
            let job = inline(&shown(&log.job));
            match log.lines.as_deref() {
                None => format!("\nThe log of {job} could not be read here; the link has it.\n"),
                Some("") => format!("\nThe log of {job} is empty.\n"),
                Some(WITHHELD) => {
                    format!("\nThe last lines of {job} are {WITHHELD}; the link has them.\n")
                }
                Some(lines) => format!(
                    "\nThe last lines of {job}:\n\n```text\n{}\n```\n",
                    sanitize_sample(lines)
                ),
            }
        });
        format!(
            "Its newest finished pipeline, [{}]({}) from {}, failed. {named}{streak}{log}",
            pipeline.id,
            inline(&pipeline.web_url),
            minute(pipeline.created_at),
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
enum State {
    Healthy,
    /// No run has been due since it was made or changed, or the newest one is not finished.
    Waiting,
    /// By a person, or by GitLab when its owner lost access.
    Paused,
    Refused {
        reason: String,
    },
    Failed(Failure),
    Missed {
        expected: Timestamp,
    },
    /// Its cron or zone cannot be read here, so a missed run would not be seen.
    Unreadable {
        why: String,
    },
}

impl Schedule {
    fn timing(&self) -> anyhow::Result<(Cron, TimeZone)> {
        Ok((
            Cron::parse(self.cron.as_deref().unwrap_or(""))?,
            kbve_cron::zone(self.cron_timezone.as_deref().unwrap_or("UTC"))?,
        ))
    }

    /// Whether a person changed it after the run due at `expected`.
    fn edited_since(&self, expected: Timestamp, cron: &Cron, zone: &TimeZone) -> bool {
        let own = cron
            .last_fire_in(self.updated_at, zone)
            .is_some_and(|due| self.updated_at.as_second() - due.as_second() <= OWN_UPDATE_SECONDS);
        self.updated_at > expected && !own
    }
}

/// A schedule is held to its own cron, so a pipeline GitLab never created is seen too.
fn judge(s: &Schedule, latest: Option<&Latest>, now: Timestamp) -> anyhow::Result<State> {
    if !s.active {
        return Ok(State::Paused);
    }
    let wrong = match latest.and_then(Latest::settled).map(|l| &l.outcome) {
        Some(Outcome::Refused(reason)) => Some(State::Refused {
            reason: reason.clone(),
        }),
        Some(Outcome::Failed(failure)) => Some(State::Failed(failure.clone())),
        _ => None,
    };
    let (cron, zone) = match s.timing() {
        Ok(timing) => timing,
        Err(e) => {
            return Ok(wrong.unwrap_or_else(|| State::Unreadable {
                why: shown(&format!("{e:#}")),
            }));
        }
    };
    let due_by = now.checked_sub(GRACE_HOURS.hours())?;
    let since = latest.map_or(s.created_at, |l| l.created_at);
    let missed = cron.last_fire_in(due_by, &zone).filter(|e| *e > since);
    let edited = missed.is_some_and(|e| s.edited_since(e, &cron, &zone));
    let passed = latest.is_some_and(|l| matches!(l.outcome, Outcome::Passed));
    Ok(match (missed, wrong) {
        (Some(expected), _) if !edited => State::Missed { expected },
        (_, Some(wrong)) => wrong,
        (None, None) if passed => State::Healthy,
        _ => State::Waiting,
    })
}

fn minute(t: Timestamp) -> String {
    t.strftime("%Y-%m-%d %H:%M UTC").to_string()
}

fn last_pipeline(latest: Option<&Latest>) -> String {
    latest.map_or_else(
        || "It has never started a pipeline.".to_string(),
        |l| {
            format!(
                "Its newest pipeline is [{}]({}), from {}.",
                l.id,
                inline(&l.web_url),
                minute(l.created_at)
            )
        },
    )
}

/// `None` when there is nothing to say yet, so its issue is left as it is.
fn standing(
    s: &Schedule,
    latest: Option<&Latest>,
    now: Timestamp,
) -> anyhow::Result<Option<Standing>> {
    struct Wrong {
        id: String,
        what: &'static str,
        labels: &'static str,
        began: Timestamp,
        seen: Timestamp,
        settled: bool,
    }
    let finished = !latest.is_some_and(|l| matches!(l.outcome, Outcome::Unsettled(_)));
    let newest = last_pipeline(latest);
    let settled = latest.and_then(Latest::settled);
    let (report, wrong) = match judge(s, latest, now)? {
        State::Waiting => return Ok(None),
        State::Healthy => (format!("The schedule works again. {newest}\n"), None),
        State::Paused => (
            format!(
                "The schedule is paused, so it starts no pipelines. {newest}\n\n\
                 A person can pause a schedule, and GitLab pauses one by itself when its owner \
                 loses access. If this is on purpose, close this issue: it stays closed until \
                 the schedule has run again and is paused anew.\n"
            ),
            Some(Wrong {
                id: signature_fingerprint("paused", ""),
                what: "is paused",
                labels: CHECK,
                began: latest.map_or(s.created_at, |l| l.created_at),
                seen: s.updated_at,
                settled: true,
            }),
        ),
        State::Refused { reason } => {
            let newest = last_pipeline(settled);
            let at = settled.map_or(now, |l| l.created_at);
            let why = if reason == WITHHELD {
                let url = settled.map_or_else(String::new, |l| inline(&l.web_url));
                format!("GitLab's reason is {WITHHELD}. Read it in [the pipeline]({url}).\n")
            } else {
                format!(
                    "GitLab's reason:\n\n```text\n{}\n```\n",
                    sanitize_sample(&reason)
                )
            };
            (
                format!(
                    "GitLab refused the pipeline before any job started, so nothing in it ran. \
                     {newest}\n\n{why}"
                ),
                Some(Wrong {
                    id: signature_fingerprint("refused", &reason),
                    what: "fails without a job",
                    labels: BROKEN,
                    began: at,
                    seen: at,
                    settled: finished,
                }),
            )
        }
        State::Failed(failure) => {
            let at = failure
                .at()
                .or(settled.map(|l| l.created_at))
                .unwrap_or(now);
            (
                settled.map_or_else(String::new, |l| failure.report(l)),
                Some(Wrong {
                    id: failure.id(),
                    what: "fails in a job",
                    labels: BROKEN,
                    began: at,
                    seen: at,
                    settled: finished,
                }),
            )
        }
        State::Missed { expected } => (
            format!(
                "No pipeline was started for the run due {}. {newest}\n",
                minute(expected)
            ),
            Some(Wrong {
                id: signature_fingerprint("missed", "active"),
                what: "stopped producing pipelines",
                labels: BROKEN,
                began: expected,
                seen: expected,
                settled: true,
            }),
        ),
        State::Unreadable { why } => (
            format!(
                "`met triage` cannot read when this schedule is due, so a run it misses would not \
                 be noticed. A pipeline GitLab refuses still is. {newest}\n\n\
                 The reason:\n\n```text\n{}\n```\n",
                sanitize_sample(&why)
            ),
            Some(Wrong {
                id: signature_fingerprint("unreadable", &why),
                what: "cannot be checked for missed runs",
                labels: CHECK,
                // Once closed, it stays closed until the cron or the zone changes.
                began: s.created_at,
                seen: s.updated_at,
                settled: finished,
            }),
        ),
    };
    let name: String = inline(&shown(s.description.as_deref().unwrap_or("")))
        .chars()
        .take(TITLE_DESCRIPTION_MAX)
        .collect();
    let verdict = wrong.map_or(Verdict::Over, |w| {
        Verdict::Wrong(Problem {
            id: w.id,
            title: format!("ci: pipeline schedule {} ({name}) {}", s.id, w.what),
            labels: w.labels,
            footer: format!(
                "- **Schedule:** {} (`{}` {})\n\n\
                 `met triage` keeps this one issue for the schedule, notes here when the reason \
                 changes or the failures have doubled, and closes it when its newest pipeline \
                 has passed.\n",
                s.id,
                one_line(&shown(s.cron.as_deref().unwrap_or(""))),
                inline(&shown(s.cron_timezone.as_deref().unwrap_or("UTC"))),
            ),
            began: w.began.to_string(),
            seen: w.seen.to_string(),
            settled: w.settled,
        })
    });
    Ok(Some(Standing {
        key: format!("metrics-schedule: {}", s.id),
        verdict,
        report,
    }))
}

/// Reads every schedule, then files, updates or closes its issue. One that cannot be read is
/// logged by itself; only when none can be is the run a failure.
pub(crate) async fn run(gitlab: &GitLab, cfg: &TriageConfig) -> anyhow::Result<()> {
    let now = Timestamp::now();
    let mut actions = Vec::new();
    let schedules = gitlab.schedules().await?;
    let mut unread = 0usize;
    for raw in &schedules {
        let id = raw["id"].as_u64().unwrap_or_default();
        let planned = async {
            let s = Schedule::deserialize(raw)?;
            let latest = gitlab.latest_pipeline(s.id).await?;
            match standing(&s, latest.as_ref(), now)? {
                Some(standing) => standing::plan(gitlab, standing).await,
                None => Ok(None),
            }
        }
        .await;
        match planned {
            Ok(action) => actions.extend(action),
            Err(e) => {
                unread += 1;
                let error = shown(&format!("{e:#}"));
                tracing::error!(schedule = id, %error, "pipeline schedule not checked");
            }
        }
    }
    triage::execute(gitlab, &actions, cfg.dry_run, "triage-schedules").await?;
    if unread > 0 && unread == schedules.len() {
        anyhow::bail!("none of the {unread} pipeline schedules could be checked");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::standing::fake::{Fake, filed};
    use crate::triage::{Action, header};

    const REASON: &str = "backup-windows: unknown keys in `extends` (.gmktec-rust)";

    fn at(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    fn schedule() -> Schedule {
        serde_json::from_value(serde_json::json!({
            "id": 4580467, "description": "windmill watch, daily", "ref": "refs/heads/main",
            "cron": "30 6 * * *", "cron_timezone": "UTC", "active": true,
            "next_run_at": "2026-12-24T06:30:00.000Z",
            "created_at": "2026-11-25T12:54:38.437Z", "updated_at": "2026-12-23T06:36:11.193Z",
        }))
        .unwrap()
    }

    fn pipeline(created_at: &str, refused: Option<&str>) -> Latest {
        Latest {
            id: 3237429322,
            created_at: at(created_at),
            web_url: "https://gitlab.com/kbve/workspace/-/pipelines/3237429322".into(),
            outcome: refused.map_or(Outcome::Passed, |r| Outcome::Refused(r.into())),
        }
    }

    const NOW: &str = "2026-12-23T10:17:00Z";

    async fn plan_for(
        fake: &Fake,
        s: &Schedule,
        latest: Option<&Latest>,
        now: &str,
    ) -> Option<Action> {
        match standing(s, latest, at(now)).unwrap() {
            Some(s) => standing::plan(fake, s).await.unwrap(),
            None => None,
        }
    }

    async fn act(fake: &Fake, latest: Option<Latest>) -> Option<Action> {
        plan_for(fake, &schedule(), latest.as_ref(), NOW).await
    }

    fn refused() -> Option<Latest> {
        Some(pipeline("2026-12-23T06:36:11.542Z", Some(REASON)))
    }

    #[tokio::test]
    async fn a_healthy_night_reports_nothing() {
        let good = Some(pipeline("2026-12-23T06:36:11.542Z", None));
        assert_eq!(act(&Fake::default(), good).await, None);
    }

    #[tokio::test]
    async fn a_refused_pipeline_is_filed_once_with_gitlabs_reason() {
        let Some(Action::Create {
            title,
            description,
            labels,
            ..
        }) = act(&Fake::default(), refused()).await
        else {
            panic!("expected a create");
        };
        assert_eq!(
            title,
            "ci: pipeline schedule 4580467 (windmill watch, daily) fails without a job"
        );
        assert!(description.contains("unknown keys in extends (.gmktec-rust)"));
        assert!(description.contains("/pipelines/3237429322"));
        assert!(labels.contains("area::ci"));
        assert!(header(&description).any(|l| l == "<!-- metrics-schedule: 4580467 -->"));

        let open = filed("opened", &description, None);
        assert_eq!(act(&open, refused()).await, None, "an hour later");
        let next_day = Latest {
            id: 3237429999,
            ..refused().unwrap()
        };
        assert_eq!(act(&open, Some(next_day)).await, None, "the same reason");
    }

    #[tokio::test]
    async fn a_withheld_reason_links_the_pipeline_and_a_description_is_withheld_too() {
        let s = Schedule {
            description: Some("nightly\nDEPLOY_TO\nKEN=hunter2".into()),
            ..schedule()
        };
        let latest = pipeline("2026-12-23T06:36:11.542Z", Some(WITHHELD));
        let Some(Action::Create {
            title, description, ..
        }) = plan_for(&Fake::default(), &s, Some(&latest), NOW).await
        else {
            panic!("expected a create");
        };
        assert!(title.contains(&format!("({WITHHELD})")), "{title}");
        assert!(!title.contains("hunter2") && !description.contains("hunter2"));
        assert!(description.contains(&format!(
            "reason is {WITHHELD}. Read it in [the pipeline]({})",
            latest.web_url
        )));
        assert!(!description.contains("```"));
    }

    #[tokio::test]
    async fn another_reason_is_noted_and_a_good_pipeline_closes() {
        let open = filed("opened", "<!-- metrics-state: another -->", None);
        assert!(matches!(
            act(&open, refused()).await,
            Some(Action::Note { iid: 9, .. })
        ));

        let good = Some(pipeline("2026-12-23T06:36:11.542Z", None));
        let Some(Action::Close { iid: 9, body, .. }) = act(&open, good.clone()).await else {
            panic!("expected a close");
        };
        let reopened_by_hand = Fake {
            notes: vec!["still looking".into(), body],
            ..open
        };
        assert_eq!(act(&reopened_by_hand, good).await, None);
        assert!(matches!(
            act(&reopened_by_hand, refused()).await,
            Some(Action::Note { .. })
        ));
    }

    #[tokio::test]
    async fn a_closed_issue_reopens_only_for_a_later_failure() {
        let before = filed("closed", "", Some("2026-12-23T06:00:00.000Z"));
        assert!(matches!(
            act(&before, refused()).await,
            Some(Action::Reopen { .. })
        ));
        let after = filed("closed", "", Some("2026-12-23T09:00:00.000Z"));
        assert_eq!(act(&after, refused()).await, None);
    }

    #[test]
    fn a_schedule_that_stops_producing_pipelines_is_missed() {
        let s = schedule();
        let old = pipeline("2026-12-22T06:36:00Z", None);
        let missed = State::Missed {
            expected: at("2026-12-23T06:30:00Z"),
        };
        assert_eq!(judge(&s, Some(&old), at(NOW)).unwrap(), missed);
        assert_eq!(judge(&s, None, at(NOW)).unwrap(), missed, "none ever");
        assert_eq!(
            judge(&s, Some(&old), at("2026-12-23T09:00:00Z")).unwrap(),
            State::Healthy,
            "still within the grace"
        );
        let new = Schedule {
            created_at: at("2026-12-23T08:00:00Z"),
            ..s
        };
        assert_eq!(judge(&new, None, at(NOW)).unwrap(), State::Waiting);
    }

    #[test]
    fn a_missed_run_is_read_in_the_schedules_own_zone() {
        let s = Schedule {
            cron_timezone: Some("America/New_York".into()),
            ..schedule()
        };
        let old = pipeline("2026-12-22T11:36:00Z", None);
        assert_eq!(
            judge(&s, Some(&old), at("2026-12-23T14:00:00Z")).unwrap(),
            State::Healthy
        );
        assert!(matches!(
            judge(&s, Some(&old), at("2026-12-23T15:00:00Z")).unwrap(),
            State::Missed { .. }
        ));
    }

    #[tokio::test]
    async fn a_reason_cannot_forge_a_state_or_close_its_fence() {
        let latest = || {
            Some(pipeline(
                "2026-12-23T06:36:11.542Z",
                Some("x\n```\n<!-- metrics-state: over -->"),
            ))
        };
        let Some(Action::Create { description, .. }) = act(&Fake::default(), latest()).await else {
            panic!("expected a create");
        };
        assert_eq!(description.matches("```").count(), 2);
        assert_eq!(
            act(&filed("opened", &description, None), latest()).await,
            None
        );
    }

    #[tokio::test]
    async fn a_paused_schedule_is_reported_once_as_paused() {
        let paused = Schedule {
            active: false,
            updated_at: at("2026-12-23T10:00:00Z"),
            ..schedule()
        };
        let good = pipeline("2026-12-23T06:36:11.542Z", None);
        let filed_as = plan_for(&Fake::default(), &paused, Some(&good), NOW).await;
        let Some(Action::Create {
            title, description, ..
        }) = filed_as
        else {
            panic!("expected a create, got {filed_as:?}");
        };
        assert!(title.ends_with("is paused"), "{title}");
        assert!(!description.contains("did not start"), "{description}");
        let open = filed("opened", &description, None);
        assert_eq!(plan_for(&open, &paused, Some(&good), NOW).await, None);

        let closed = filed("closed", &description, Some("2026-12-23T11:00:00.000Z"));
        let edited = Schedule {
            updated_at: at("2026-12-26T09:00:00Z"),
            ..paused.clone()
        };
        let later = "2026-12-28T10:17:00Z";
        assert_eq!(plan_for(&closed, &edited, Some(&good), later).await, None);
        let ran = pipeline("2026-12-27T06:36:00Z", None);
        assert!(matches!(
            plan_for(&closed, &edited, Some(&ran), later).await,
            Some(Action::Reopen { .. })
        ));
    }

    #[tokio::test]
    async fn a_schedule_just_switched_on_or_moved_has_missed_nothing() {
        let edited = Schedule {
            updated_at: at("2026-12-23T10:10:00Z"),
            ..schedule()
        };
        let before_the_pause = pipeline("2026-12-01T06:36:00Z", None);
        let fake = Fake::default();
        assert_eq!(
            plan_for(&fake, &edited, Some(&before_the_pause), NOW).await,
            None
        );
        let moved = Schedule {
            cron: Some("0 6 * * *".into()),
            ..edited.clone()
        };
        let noon = pipeline("2026-12-22T12:06:00Z", None);
        assert_eq!(plan_for(&fake, &moved, Some(&noon), NOW).await, None);

        assert!(
            plan_for(
                &fake,
                &edited,
                Some(&before_the_pause),
                "2026-12-24T10:17:00Z"
            )
            .await
            .is_some(),
            "the first run due after the change is held to it"
        );
        let own_bump = Schedule {
            updated_at: at("2026-12-23T06:40:22Z"),
            ..schedule()
        };
        let yesterday = pipeline("2026-12-22T06:36:00Z", None);
        assert!(
            plan_for(&fake, &own_bump, Some(&yesterday), NOW)
                .await
                .is_some(),
            "GitLab's own update at a run is not an edit"
        );
        let hourly = Schedule {
            cron: Some("0 * * * *".into()),
            updated_at: at("2026-12-23T10:06:00Z"),
            ..schedule()
        };
        assert!(
            plan_for(&fake, &hourly, Some(&yesterday), NOW)
                .await
                .is_some()
        );
    }

    #[test]
    fn a_zone_or_cron_in_gitlabs_own_forms_is_held_to() {
        let old = pipeline("2026-12-20T11:36:00Z", None);
        let missed = |cron: &str, zone: &str, expected| {
            let s = Schedule {
                cron: Some(cron.into()),
                cron_timezone: Some(zone.into()),
                updated_at: at("2026-12-20T11:36:00Z"),
                ..schedule()
            };
            let expected = at(expected);
            let judged = judge(&s, Some(&old), at("2026-12-23T15:17:00Z")).unwrap();
            assert_eq!(judged, State::Missed { expected }, "{cron} {zone}");
        };
        let eastern = "Eastern Time (US & Canada)";
        missed("30 6 * * *", eastern, "2026-12-23T11:30:00Z");
        missed("30 6 * * mon", "UTC", "2026-12-21T06:30:00Z");
        missed("30  6 * * *", "UTC", "2026-12-23T06:30:00Z");
        missed("@daily", "UTC", "2026-12-23T00:00:00Z");
    }

    #[tokio::test]
    async fn one_that_cannot_be_read_is_an_issue_of_its_own() {
        let good = pipeline("2026-12-23T06:36:11.542Z", None);
        for (cron, zone) in [
            (Some("30 6 * * *"), "Mars/Olympus"),
            (Some("0~30 6 * * *"), "UTC"),
            (None, "UTC"),
        ] {
            let odd = Schedule {
                cron: cron.map(Into::into),
                cron_timezone: Some(zone.into()),
                ..schedule()
            };
            let Some(Action::Create {
                title, description, ..
            }) = plan_for(&Fake::default(), &odd, Some(&good), NOW).await
            else {
                panic!("expected a create for {cron:?} {zone}");
            };
            assert!(title.ends_with("cannot be checked for missed runs"));
            let open = filed("opened", &description, None);
            assert_eq!(plan_for(&open, &odd, Some(&good), NOW).await, None);
            let closed = filed("closed", &description, Some("2026-12-23T01:00:00.000Z"));
            assert_eq!(
                plan_for(&closed, &odd, Some(&good), NOW).await,
                None,
                "GitLab updating it at a run does not reopen"
            );
            assert!(matches!(
                plan_for(&open, &schedule(), Some(&good), NOW).await,
                Some(Action::Close { .. })
            ));
            let refused = judge(&odd, refused().as_ref(), at(NOW)).unwrap();
            assert!(matches!(refused, State::Refused { .. }));
        }
    }

    #[tokio::test]
    async fn pausing_after_this_job_closed_the_issue_is_reported() {
        let paused = Schedule {
            active: false,
            updated_at: at("2026-12-23T10:00:00Z"),
            ..schedule()
        };
        let good = pipeline("2026-12-20T06:36:00Z", None);
        let closed = Fake {
            notes: vec!["<!-- metrics-state: over -->".into()],
            ..filed("closed", "", Some("2026-12-20T07:17:00.000Z"))
        };
        assert!(matches!(
            plan_for(&closed, &paused, Some(&good), NOW).await,
            Some(Action::Reopen { .. })
        ));
    }

    #[tokio::test]
    async fn an_open_issue_waits_for_the_first_run_after_a_change() {
        let resumed = Schedule {
            updated_at: at("2026-12-23T10:10:00Z"),
            ..schedule()
        };
        let old = pipeline("2026-12-01T06:36:00Z", None);
        let open = filed("opened", "<!-- metrics-state: paused -->", None);
        assert_eq!(plan_for(&open, &resumed, Some(&old), NOW).await, None);
        let ran = pipeline("2026-12-24T06:36:00Z", None);
        assert!(matches!(
            plan_for(&open, &resumed, Some(&ran), "2026-12-24T10:17:00Z").await,
            Some(Action::Close { .. })
        ));
    }

    fn failed(created_at: &str, red: usize) -> Latest {
        let job = FailedJob {
            name: "dashboard-feeds".into(),
            url: "https://gitlab.com/kbve/workspace/-/jobs/18269158851".into(),
            reason: Some("script_failure".into()),
            finished_at: Some(at(created_at) + 5.minutes()),
        };
        Latest {
            outcome: Outcome::Failed(Failure {
                jobs: vec![job],
                log: Some(JobLog {
                    job: "dashboard-feeds".into(),
                    lines: Some(
                        "cargo metadata exited 101\n```\n<!-- metrics-state: over -->".into(),
                    ),
                }),
                red,
                red_since: at("2026-12-16T06:36:53Z"),
            }),
            ..pipeline(created_at, None)
        }
    }

    fn unsettled(created_at: &str, behind: Option<Latest>) -> Latest {
        Latest {
            id: 3237439999,
            outcome: Outcome::Unsettled(behind.map(Box::new)),
            ..pipeline(created_at, None)
        }
    }

    const TODAY: &str = "2026-12-23T06:36:11.542Z";

    async fn filed_for(latest: Latest) -> (String, String) {
        match act(&Fake::default(), Some(latest)).await {
            Some(Action::Create {
                title, description, ..
            }) => (title, description),
            other => panic!("expected a create, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_failed_job_is_filed_once_with_its_link_and_last_lines() {
        let (title, description) = filed_for(failed(TODAY, 1)).await;
        assert!(title.ends_with("(windmill watch, daily) fails in a job"));
        assert!(description.contains(
            "[dashboard-feeds](https://gitlab.com/kbve/workspace/-/jobs/18269158851) (script failure)"
        ));
        assert!(description.contains("/pipelines/3237429322"));
        assert!(description.contains("cargo metadata exited 101"));
        assert_eq!(description.matches("```").count(), 2, "the fence holds");
        assert!(!description.contains("None of its last"));

        let open = filed("opened", &description, None);
        assert_eq!(act(&open, Some(failed(TODAY, 1))).await, None, "an hour on");
    }

    #[tokio::test]
    async fn a_repeated_failure_is_noted_when_its_count_has_doubled() {
        let mut open = filed("opened", &filed_for(failed(TODAY, 1)).await.1, None);
        let mut noted = Vec::new();
        for red in 2..=20 {
            if let Some(Action::Note { body, .. }) = act(&open, Some(failed(TODAY, red))).await {
                assert!(body.contains(&format!(
                    "None of its last {red} finished pipelines passed, the first of them from \
                     2026-12-16 06:36 UTC"
                )));
                noted.push(red);
                open.notes.insert(0, body);
            }
        }
        assert_eq!(noted, [2, 4, 8, 16]);
    }

    #[tokio::test]
    async fn another_job_or_a_refusal_after_it_is_noted_on_the_same_issue() {
        let open = filed("opened", &filed_for(failed(TODAY, 1)).await.1, None);
        let mut other = failed(TODAY, 1);
        if let Outcome::Failed(f) = &mut other.outcome {
            f.jobs[0].name = "windmill-watch".into();
        }
        assert!(matches!(
            act(&open, Some(other)).await,
            Some(Action::Note { iid: 9, .. })
        ));
        assert!(matches!(
            act(&open, refused()).await,
            Some(Action::Note { iid: 9, .. })
        ));
    }

    #[tokio::test]
    async fn a_failed_jobs_issue_closes_only_when_a_later_pipeline_has_passed() {
        let before = failed("2026-12-22T06:36:09Z", 1);
        let that_day = "2026-12-22T10:17:00Z";
        let filed_as = plan_for(&Fake::default(), &schedule(), Some(&before), that_day).await;
        let Some(Action::Create { description, .. }) = filed_as else {
            panic!("expected a create, got {filed_as:?}");
        };
        let open = filed("opened", &description, None);
        let started = unsettled(TODAY, Some(before));
        assert_eq!(act(&open, Some(started)).await, None, "it merely started");
        assert!(matches!(
            act(&open, Some(pipeline(TODAY, None))).await,
            Some(Action::Close { iid: 9, .. })
        ));
    }

    #[tokio::test]
    async fn a_pipeline_that_runs_or_was_canceled_opens_and_closes_nothing() {
        let good = pipeline("2026-12-22T06:36:09Z", None);
        for behind in [None, Some(good)] {
            let latest = Some(unsettled(TODAY, behind));
            assert_eq!(act(&Fake::default(), latest.clone()).await, None);
            let missed = filed("opened", "<!-- metrics-state: missed -->", None);
            assert_eq!(act(&missed, latest).await, None);
        }
    }

    #[tokio::test]
    async fn a_failure_behind_an_unfinished_pipeline_is_still_reported() {
        let behind = Latest {
            id: 3231800466,
            web_url: "https://gitlab.com/kbve/workspace/-/pipelines/3231800466".into(),
            ..failed("2026-12-22T06:36:09Z", 1)
        };
        let (_, description) = filed_for(unsettled(TODAY, Some(behind))).await;
        assert!(description.contains("/pipelines/3231800466"));
        assert!(!description.contains("3237439999"));
    }

    #[tokio::test]
    async fn an_open_issue_is_left_alone_while_the_newest_failure_is_retried() {
        let first = failed("2026-12-22T06:36:09Z", 1);
        let open = filed("opened", &filed_for(failed(TODAY, 2)).await.1, None);
        for round in 1..=2 {
            let retried = Some(unsettled(TODAY, Some(first.clone())));
            assert_eq!(act(&open, retried).await, None, "retry {round} runs");
            let again = Some(failed(TODAY, 2));
            assert_eq!(act(&open, again).await, None, "retry {round} failed");
        }
        for behind in [refused().unwrap(), pipeline(TODAY, None)] {
            let canceled = Some(unsettled(TODAY, Some(behind)));
            assert_eq!(act(&open, canceled).await, None);
        }
        assert!(matches!(
            act(&open, Some(pipeline(TODAY, None))).await,
            Some(Action::Close { iid: 9, .. })
        ));
    }

    #[tokio::test]
    async fn a_retry_does_not_note_that_the_cron_cannot_be_read() {
        let odd = Schedule {
            cron: Some("0~30 6 * * *".into()),
            ..schedule()
        };
        let open = filed("opened", &filed_for(failed(TODAY, 1)).await.1, None);
        let good = pipeline("2026-12-22T06:36:09Z", None);
        let retried = unsettled(TODAY, Some(good));
        assert_eq!(plan_for(&open, &odd, Some(&retried), NOW).await, None);
    }

    #[tokio::test]
    async fn a_closed_issue_reopens_for_a_new_failure_behind_an_unfinished_pipeline() {
        let description = filed_for(failed("2026-12-20T06:36:09Z", 1)).await.1;
        let closed = Fake {
            notes: vec!["<!-- metrics-state: over -->".into()],
            ..filed("closed", &description, Some("2026-12-21T07:17:00.000Z"))
        };
        let latest = unsettled(TODAY, Some(failed("2026-12-22T06:36:09Z", 1)));
        assert!(matches!(
            act(&closed, Some(latest)).await,
            Some(Action::Reopen { .. })
        ));
    }

    #[tokio::test]
    async fn an_issue_closed_by_hand_reopens_for_a_retry_that_failed_again() {
        let description = filed_for(failed(TODAY, 1)).await.1;
        let closed = |at| filed("closed", &description, Some(at));
        assert!(matches!(
            act(&closed("2026-12-23T06:40:00.000Z"), Some(failed(TODAY, 1))).await,
            Some(Action::Reopen { .. })
        ));
        let after = closed("2026-12-23T06:50:00.000Z");
        assert_eq!(act(&after, Some(failed(TODAY, 1))).await, None);
    }

    #[tokio::test]
    async fn a_log_that_is_withheld_or_unread_still_names_the_job() {
        for (lines, says) in [
            (Some(WITHHELD.to_string()), "credential; the link has them"),
            (None, "The log of dashboard-feeds could not be read"),
            (Some(String::new()), "The log of dashboard-feeds is empty"),
        ] {
            let mut latest = failed(TODAY, 1);
            if let Outcome::Failed(f) = &mut latest.outcome {
                f.log.as_mut().unwrap().lines = lines;
            }
            let (_, description) = filed_for(latest).await;
            assert!(description.contains(says), "{description}");
            assert!(description.contains("[dashboard-feeds](https://"));
            assert!(!description.contains("```"));
        }
    }

    #[tokio::test]
    async fn a_failure_without_a_log_says_nothing_about_one() {
        let mut latest = failed(TODAY, 1);
        if let Outcome::Failed(f) = &mut latest.outcome {
            f.log = None;
        }
        let (_, description) = filed_for(latest).await;
        assert!(description.contains("[dashboard-feeds](https://"));
        assert!(!description.contains("log"), "{description}");
        assert!(!description.contains("last lines"));
    }
}
