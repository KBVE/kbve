//! Issues the owner handed out from Discord: the discordsh bot labels them, the master gets them.

use super::{forge, relay};

pub const LABEL: &str = "dispatch::claude";
/// The discordsh bot's GitLab account (project token `discordsh`); `HANDY_DISPATCH_BOT` overrides it.
const BOT: &str = "project_86517033_bot_48d12974c5aeba0d48c3a6c733b29801";

trait Board {
    fn marked(&self) -> Result<Vec<u64>, String>;
    fn added_by(&self, issue: u64) -> Result<Option<String>, String>;
    fn unmark(&self, issue: u64) -> Result<(), String>;
    fn hand_out(&self, issue: u64) -> Result<(), String>;
}

struct Live<'a> {
    repo: &'a str,
}

impl Board for Live<'_> {
    fn marked(&self) -> Result<Vec<u64>, String> {
        let issues = forge::list_issues(self.repo, Some("open"), Some(vec![LABEL]), Some(20))?;
        Ok(issues.into_iter().map(|i| i.number).collect())
    }

    fn added_by(&self, issue: u64) -> Result<Option<String>, String> {
        forge::label_added_by(self.repo, issue, LABEL)
    }

    fn unmark(&self, issue: u64) -> Result<(), String> {
        forge::update_labels(self.repo, issue, vec![], vec![LABEL])
    }

    fn hand_out(&self, issue: u64) -> Result<(), String> {
        relay::notify_master(&format!(
            "[owner] The owner hands out #{issue} from Discord: run `handy spawn` for it, then \
review its MR as AGENTS.md describes."
        ))
    }
}

fn bots() -> Vec<String> {
    let names: Vec<String> = std::env::var("HANDY_DISPATCH_BOT")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if names.is_empty() {
        vec![BOT.to_string()]
    } else {
        names
    }
}

/// Hands every issue the bot marked to the master; a mark set by anyone else is dropped unheeded.
pub fn sweep(repo: &str) -> Result<Vec<u64>, String> {
    run(&Live { repo }, &bots())
}

/// The mark comes off before the hand-out, so a failed unmark cannot hand an issue out twice.
fn run(board: &impl Board, bots: &[String]) -> Result<Vec<u64>, String> {
    let mut handed = Vec::new();
    for issue in board.marked()? {
        let by = board.added_by(issue)?;
        board.unmark(issue)?;
        if by.as_ref().is_some_and(|u| bots.contains(u)) {
            board.hand_out(issue)?;
            handed.push(issue);
        } else {
            log::warn!("dispatch: #{issue} marked by {by:?}, not the discordsh bot; ignored");
        }
    }
    Ok(handed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Fake {
        marks: RefCell<HashMap<u64, Option<String>>>,
        handed: RefCell<Vec<u64>>,
        unmark_fails: bool,
    }

    impl Fake {
        fn with(marks: &[(u64, Option<&str>)]) -> Self {
            Self {
                marks: RefCell::new(
                    marks
                        .iter()
                        .map(|(n, by)| (*n, by.map(str::to_string)))
                        .collect(),
                ),
                ..Self::default()
            }
        }
    }

    impl Board for Fake {
        fn marked(&self) -> Result<Vec<u64>, String> {
            let mut v: Vec<u64> = self.marks.borrow().keys().copied().collect();
            v.sort();
            Ok(v)
        }
        fn added_by(&self, issue: u64) -> Result<Option<String>, String> {
            Ok(self.marks.borrow().get(&issue).cloned().flatten())
        }
        fn unmark(&self, issue: u64) -> Result<(), String> {
            if self.unmark_fails {
                return Err("403".into());
            }
            self.marks.borrow_mut().remove(&issue);
            Ok(())
        }
        fn hand_out(&self, issue: u64) -> Result<(), String> {
            self.handed.borrow_mut().push(issue);
            Ok(())
        }
    }

    fn bot() -> Vec<String> {
        vec!["discordsh-bot".to_string()]
    }

    #[test]
    fn only_a_mark_the_bot_set_is_handed_out() {
        let board = Fake::with(&[(1, Some("discordsh-bot")), (2, Some("someone")), (3, None)]);
        assert_eq!(run(&board, &bot()).unwrap(), [1]);
        assert_eq!(*board.handed.borrow(), [1]);
    }

    #[test]
    fn every_mark_comes_off_once_handled() {
        let board = Fake::with(&[(1, Some("discordsh-bot")), (2, Some("someone"))]);
        run(&board, &bot()).unwrap();
        assert!(board.marks.borrow().is_empty());
        assert!(run(&board, &bot()).unwrap().is_empty());
        assert_eq!(*board.handed.borrow(), [1]);
    }

    #[test]
    fn a_mark_that_cannot_come_off_is_not_handed_out() {
        let board = Fake {
            unmark_fails: true,
            ..Fake::with(&[(1, Some("discordsh-bot"))])
        };
        assert!(run(&board, &bot()).is_err());
        assert!(board.handed.borrow().is_empty());
    }
}
