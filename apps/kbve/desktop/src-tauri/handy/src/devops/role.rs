//! Who is speaking in handy, the label their messages carry, and what each may do.

use super::master::{MASTER_SESSION, REVIEWER_SESSION};
use super::research::RESEARCH_SESSION;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The human, at a shell or by their own Discord account.
    Owner,
    /// The Discord voice layer: hears the owner, speaks for the master.
    Voice,
    /// The voice layer while a staff member, or anyone but the owner, is speaking.
    Staff,
    Master,
    /// Reviews and merges the MRs the master hands it.
    Reviewer,
    Worker,
    /// Looks into a question and files tickets.
    Research,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Perm {
    /// See sessions, usage and the queues.
    Read,
    /// Read a session's screen, which may show what only the team should see.
    Screen,
    /// Start a research session.
    Research,
    /// Open a held ticket to workers.
    Approve,
    /// Tell the master something: a hook's report or `handy done`.
    Report,
    /// The master's own inbox hooks.
    Inbox,
    /// Type into the master's session.
    Relay,
    /// Type into any session, or notify the owner.
    Direct,
    /// Start, stop or redirect workers, and set issues aside.
    Assign,
    /// What only the owner does, such as replacing the master.
    Own,
}

pub const VOICE_SESSION: &str = "handy-voice";

impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Role::Owner => "<O>",
            Role::Voice | Role::Staff => "<V>",
            Role::Master => "<M>",
            Role::Reviewer => "<R>",
            Role::Worker => "<W>",
            Role::Research => "<S>",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Voice => "voice",
            Role::Staff => "staff",
            Role::Master => "master",
            Role::Reviewer => "reviewer",
            Role::Worker => "worker",
            Role::Research => "research",
        }
    }

    fn parse(s: &str) -> Option<Role> {
        match s {
            "owner" => Some(Role::Owner),
            "voice" => Some(Role::Voice),
            "staff" => Some(Role::Staff),
            "master" => Some(Role::Master),
            "reviewer" => Some(Role::Reviewer),
            "worker" => Some(Role::Worker),
            "research" => Some(Role::Research),
            _ => None,
        }
    }

    pub fn may(self, perm: Perm) -> bool {
        use Perm::*;
        match self {
            Role::Owner => true,
            Role::Master => {
                matches!(
                    perm,
                    Read | Screen | Research | Inbox | Relay | Direct | Assign
                )
            }
            Role::Voice => {
                matches!(perm, Read | Screen | Research | Approve | Report | Relay)
            }
            Role::Staff => matches!(perm, Read | Research),
            Role::Reviewer => matches!(perm, Read | Screen | Report | Direct),
            Role::Worker | Role::Research => matches!(perm, Read | Screen | Report),
        }
    }

    /// `HANDY_ROLE` when set, else what `HANDY_SESSION` names; a shell with neither is the owner.
    pub fn of(role: Option<&str>, session: Option<&str>) -> Role {
        if let Some(r) = role.and_then(Role::parse) {
            return r;
        }
        match session {
            Some(MASTER_SESSION) => Role::Master,
            Some(s) if s.starts_with(REVIEWER_SESSION) => Role::Reviewer,
            Some(VOICE_SESSION) => Role::Voice,
            Some(s) if s.starts_with(RESEARCH_SESSION) => Role::Research,
            Some(s) if s.starts_with("handy-") => Role::Worker,
            _ => Role::Owner,
        }
    }

    pub fn current() -> Role {
        Role::of(
            std::env::var("HANDY_ROLE").ok().as_deref(),
            std::env::var("HANDY_SESSION").ok().as_deref(),
        )
    }
}

/// What a `handy` command needs; `send` depends on whom it types to.
pub fn needs(cmd: &str, args: &[String]) -> Perm {
    match cmd {
        "report" | "done" | "tell" => Perm::Report,
        "inbox" => Perm::Inbox,
        "send" if args.first().map(String::as_str) == Some(MASTER_SESSION) => Perm::Relay,
        "send" | "notify" | "ask" => Perm::Direct,
        "spawn" | "mr" | "stop" | "takeover" | "skip" | "reviewers" | "restart-reviewer" => {
            Perm::Assign
        }
        "restart-master" => Perm::Own,
        "peek" => Perm::Screen,
        "research" => Perm::Research,
        "approve" if !args.is_empty() => Perm::Approve,
        "review" if args.first().map(String::as_str) == Some("--which") => Perm::Read,
        "review" => Perm::Direct,
        _ => Perm::Read,
    }
}

pub fn check(role: Role, cmd: &str, args: &[String]) -> Result<(), String> {
    let perm = needs(cmd, args);
    if role.may(perm) {
        return Ok(());
    }
    Err(format!(
        "{} the {} may not `handy {cmd}`; {}",
        role.label(),
        role.name(),
        match role {
            Role::Worker | Role::Research => {
                "end your turn with a report and the master will act on it"
            }
            Role::Staff => "only the owner can ask for that",
            Role::Voice => "relay it to the master with `handy send handy-master`",
            Role::Reviewer => "end your turn with a report and the master will assign it",
            _ => "ask the owner",
        }
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_role_comes_from_its_env() {
        assert_eq!(Role::of(None, None), Role::Owner);
        assert_eq!(Role::of(None, Some("handy-master")), Role::Master);
        assert_eq!(Role::of(None, Some("handy-voice")), Role::Voice);
        assert_eq!(Role::of(None, Some("handy-issue-80-1")), Role::Worker);
        assert_eq!(Role::of(None, Some("handy-takeover-7")), Role::Worker);
        assert_eq!(Role::of(Some("voice"), Some("handy-issue-1")), Role::Voice);
        assert_eq!(Role::of(Some("nonsense"), None), Role::Owner);
    }

    #[test]
    fn each_role_does_only_its_part() {
        let w = Role::Worker;
        assert!(check(w, "list", &[]).is_ok());
        assert!(check(w, "done", &a(&["finished"])).is_ok());
        assert!(check(w, "spawn", &a(&["12"])).is_err());
        assert!(check(w, "send", &a(&["handy-master", "hi"])).is_err());
        assert!(check(w, "stop", &a(&["handy-issue-2-1"])).is_err());

        let v = Role::Voice;
        assert!(check(v, "send", &a(&["handy-master", "merge 1163"])).is_ok());
        assert!(check(v, "send", &a(&["handy-issue-2-1", "x"])).is_err());
        assert!(check(v, "takeover", &a(&["7"])).is_err());
        assert!(check(v, "mrs", &[]).is_ok());
        assert!(check(v, "tell", &a(&["merge 1163"])).is_ok());

        let m = Role::Master;
        assert!(check(m, "send", &a(&["handy-voice", "done"])).is_ok());
        assert!(check(m, "spawn", &a(&["12"])).is_ok());
        assert!(check(m, "send", &a(&["handy-issue-2-1", "x"])).is_ok());
        assert!(check(m, "inbox", &a(&["drain"])).is_ok());
        assert!(check(m, "report", &a(&["stop"])).is_err());

        let r = Role::Reviewer;
        assert!(check(r, "send", &a(&["handy-issue-2-1", "fix the findings"])).is_ok());
        assert!(check(r, "notify", &a(&["!1174", "needs you"])).is_ok());
        assert!(check(r, "mrs", &[]).is_ok());
        assert!(check(r, "spawn", &a(&["12"])).is_err());
        assert!(check(r, "takeover", &a(&["7"])).is_err());
        assert!(check(r, "send", &a(&["handy-master", "x"])).is_err());
        assert_eq!(Role::of(None, Some("handy-reviewer-2")), Role::Reviewer);
        assert!(check(Role::Master, "review", &a(&["1174"])).is_ok());
        assert!(check(Role::Worker, "review", &a(&["1174"])).is_err());
        assert!(check(Role::Worker, "review", &a(&["--which", "1174"])).is_ok());
        assert_eq!(Role::Reviewer.label(), "<R>");

        assert!(check(Role::Owner, "takeover", &a(&["7"])).is_ok());
        assert!(check(Role::Owner, "restart-master", &[]).is_ok());
        assert!(check(Role::Master, "restart-master", &[]).is_err());
        assert!(check(Role::Reviewer, "restart-master", &[]).is_err());
        assert!(check(Role::Master, "restart-reviewer", &[]).is_ok());
        assert!(check(Role::Reviewer, "restart-reviewer", &[]).is_err());
        assert!(check(Role::Worker, "restart-reviewer", &[]).is_err());
    }

    #[test]
    fn a_refusal_names_the_role_and_the_way_round() {
        let e = check(Role::Worker, "spawn", &a(&["1"])).unwrap_err();
        assert!(e.starts_with("<W> the worker may not `handy spawn`"));
        assert!(e.contains("report"));
    }

    #[test]
    fn staff_ask_and_research_but_order_nothing() {
        let a = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        for cmd in ["list", "counts", "next", "research"] {
            assert!(check(Role::Staff, cmd, &a(&["1"])).is_ok(), "{cmd}");
        }
        for cmd in [
            "tell",
            "done",
            "send",
            "spawn",
            "mr",
            "stop",
            "skip",
            "takeover",
            "review",
            "approve",
            "peek",
            "notify",
            "ask",
            "inbox",
            "restart-master",
        ] {
            assert!(check(Role::Staff, cmd, &a(&["1"])).is_err(), "{cmd}");
        }
        assert_eq!(Role::of(Some("staff"), Some("handy-voice")), Role::Staff);
    }

    #[test]
    fn only_the_owner_approves_a_held_ticket() {
        let n = ["480".to_string()];
        assert!(check(Role::Owner, "approve", &n).is_ok());
        assert!(check(Role::Voice, "approve", &n).is_ok());
        for r in [
            Role::Master,
            Role::Reviewer,
            Role::Worker,
            Role::Research,
            Role::Staff,
        ] {
            assert!(check(r, "approve", &n).is_err(), "{}", r.name());
        }
        assert!(
            check(Role::Master, "approve", &[]).is_ok(),
            "listing is open"
        );
        let s = Role::of(None, Some("handy-research-17"));
        assert_eq!(s, Role::Research);
        assert!(check(s, "spawn", &n).is_err() && check(s, "research", &n).is_err());
    }
}
