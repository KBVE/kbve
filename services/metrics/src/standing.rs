//! One rolling issue per thing that can be wrong: noted when the problem changes, closed when
//! it is proven over, reopened only for a new one.

use crate::triage::{Action, Tracker, header, one_line, should_reopen};

const OVER: &str = "over";
const QUIET: &str = "quiet";

pub(crate) struct Standing {
    /// Names the thing in the issue's marker and in GitLab's search.
    pub key: String,
    pub verdict: Verdict,
    /// What to say about it now.
    pub report: String,
}

pub(crate) enum Verdict {
    /// Proven right again: an open issue is closed.
    Over,
    /// No longer reported, which proves nothing: an open issue is noted once and stays open.
    Quiet,
    Wrong(Problem),
}

pub(crate) struct Problem {
    /// Changes when the problem does, not each time it is seen.
    pub id: String,
    pub title: String,
    pub labels: &'static str,
    /// Written once, under the first report.
    pub footer: String,
    /// An issue closed on this same problem is reopened when it began again after that.
    pub began: String,
    /// An issue closed on anything else is reopened when this is after that.
    pub seen: String,
    /// False while a run is going that may change it: an open issue is then left as it is.
    pub settled: bool,
}

fn state_marker(id: &str) -> String {
    format!("<!-- metrics-state: {id} -->")
}

fn parse_state(body: &str) -> Option<&str> {
    header(body).find_map(|l| l.strip_prefix("<!-- metrics-state: ")?.strip_suffix(" -->"))
}

/// For markdown outside a fence: one line, no backtick, no HTML, no mention.
pub(crate) fn inline(s: &str) -> String {
    one_line(s).replace('<', "&lt;").replace('@', "@\u{200b}")
}

pub(crate) async fn plan<T: Tracker>(tracker: &T, s: Standing) -> anyhow::Result<Option<Action>> {
    let Standing {
        key,
        verdict,
        report,
    } = s;
    let marker = format!("<!-- {key} -->");
    let id = match &verdict {
        Verdict::Over => OVER,
        Verdict::Quiet => QUIET,
        Verdict::Wrong(p) => &p.id,
    };
    let body = format!("{}\n\n{report}", state_marker(id));
    let Some(issue) = tracker.find(&key, &marker).await? else {
        let Verdict::Wrong(p) = verdict else {
            return Ok(None);
        };
        return Ok(Some(Action::Create {
            key,
            title: p.title,
            description: format!("{marker}\n{body}\n{}", p.footer),
            labels: p.labels.to_string(),
        }));
    };
    let iid = issue.iid;
    let closed = issue.state == "closed";
    if closed && !matches!(verdict, Verdict::Wrong(_)) {
        return Ok(None);
    }
    let notes = tracker.notes(iid).await?;
    let described = issue.description.as_deref().unwrap_or("");
    let mut states = notes
        .iter()
        .filter_map(|n| parse_state(n))
        .chain(parse_state(described))
        .peekable();
    let quiet = states.peek() == Some(&QUIET);
    let last = states.find(|s| *s != QUIET);
    Ok(match &verdict {
        Verdict::Wrong(p) if closed => {
            let since = if last == Some(id) { &p.began } else { &p.seen };
            should_reopen(since, issue.closed_at.as_deref()).then_some(Action::Reopen {
                iid,
                key,
                body,
            })
        }
        Verdict::Wrong(p) => {
            (p.settled && last != Some(id)).then_some(Action::Note { iid, key, body })
        }
        Verdict::Quiet => (!quiet).then_some(Action::Note { iid, key, body }),
        // Over, yet open: a person reopened it, so it is left to them.
        Verdict::Over => (last != Some(OVER)).then_some(Action::Close { iid, key, body }),
    })
}

#[cfg(test)]
pub(crate) mod fake {
    use super::*;
    use crate::triage::Issue;

    #[derive(Default, Clone)]
    pub(crate) struct Fake {
        pub issue: Option<Issue>,
        pub notes: Vec<String>,
    }

    impl Tracker for Fake {
        async fn find(&self, _search: &str, _marker: &str) -> anyhow::Result<Option<Issue>> {
            Ok(self.issue.clone())
        }
        async fn notes(&self, _iid: u64) -> anyhow::Result<Vec<String>> {
            Ok(self.notes.clone())
        }
    }

    pub(crate) fn filed(state: &str, description: &str, closed_at: Option<&str>) -> Fake {
        Fake {
            issue: Some(Issue {
                iid: 9,
                state: state.into(),
                description: Some(description.into()),
                closed_at: closed_at.map(Into::into),
            }),
            notes: Vec::new(),
        }
    }
}
