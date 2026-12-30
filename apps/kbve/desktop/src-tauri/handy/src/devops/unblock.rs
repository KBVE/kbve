//! Clears status::blocked once every issue a "Waits on" sentence names has closed;
//! GitLab's own blocked-by links need a paid license.

use super::forge;
use super::relay;

const BLOCKED: &str = "status::blocked";

/// The issues a "Waits on #A, #B and #C" sentence in an issue's body names.
pub fn waits_on(body: &str) -> Vec<u64> {
    let mut out = Vec::new();
    let lower = body.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find("waits on") {
        let start = from + at + "waits on".len();
        let sentence = &body[start..];
        let end = sentence.find(['\n', '.']).unwrap_or(sentence.len());
        for part in sentence[..end].split('#').skip(1) {
            let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
            if let Ok(n) = digits.parse::<u64>() {
                if !out.contains(&n) {
                    out.push(n);
                }
            }
        }
        from = start;
    }
    out
}

/// Every blocked issue whose blockers have all closed loses the label and is reported.
pub fn sweep(repo: &str) -> Result<(), String> {
    let issues = forge::list_issues(repo, Some("open"), Some(vec![BLOCKED]), Some(100))?;
    for issue in issues {
        let blockers = waits_on(issue.body.as_deref().unwrap_or(""));
        if blockers.is_empty() {
            continue;
        }
        let closed = blockers.iter().all(|n| {
            forge::get_issue(repo, *n).is_ok_and(|b| b.state.eq_ignore_ascii_case("closed"))
        });
        if !closed {
            continue;
        }
        if in_hand(repo, issue.number)? {
            continue;
        }
        let names = blockers
            .iter()
            .map(|n| format!("#{n}"))
            .collect::<Vec<_>>()
            .join(", ");
        forge::update_labels(repo, issue.number, vec![], vec![BLOCKED])?;
        let _ = forge::add_comment(repo, issue.number, &format!("Unblocked: {names} closed."));
        let _ = relay::notify_master(&format!(
            "[handy] #{} unblocked ({names} closed): offer it to the owner.",
            issue.number
        ));
    }
    Ok(())
}

/// Work already under way: its blocked label is a review waiting on the owner, not a dependency.
fn in_hand(repo: &str, issue: u64) -> Result<bool, String> {
    let working = super::tmux::session_on(&format!("{repo}#{issue}"))?.is_some();
    Ok(working
        || forge::list_prs(repo, Some("open"), None, Some(100)).is_ok_and(|prs| {
            prs.iter()
                .any(|p| forge::issue_of_branch(&p.head_branch) == Some(issue))
        }))
}

#[cfg(test)]
mod tests {
    use super::super::tmux_client::stand_in::{StandIn, NEVER};
    use super::*;

    #[test]
    fn every_issue_a_waits_on_sentence_names() {
        assert_eq!(
            waits_on("Part of #361, step 3. **Waits on #362 and #363.** Scope: #99"),
            vec![362, 363]
        );
        assert_eq!(
            waits_on("Waits on #365, #367 and #366\nOut of scope: #12"),
            vec![365, 367, 366]
        );
        assert_eq!(
            waits_on("waits on #364. Also waits on #364 and #2."),
            vec![364, 2]
        );
        assert_eq!(
            waits_on("\u{130}\u{130} \u{212a} waits on #\u{2019}, #7"),
            vec![7]
        );
        assert_eq!(waits_on("\u{130} waits on\u{1f389} #8"), vec![8]);
        assert!(waits_on("Part of #361. No dependencies.").is_empty());
    }

    #[test]
    fn no_answer_is_not_an_issue_nobody_works() {
        let tmux = StandIn::new(NEVER);
        assert!(in_hand("kbve/workspace", 1).is_err());
        assert_eq!(tmux.calls().len(), 1);
    }
}
