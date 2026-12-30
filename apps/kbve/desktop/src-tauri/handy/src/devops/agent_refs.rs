//! A session's `HANDY_ISSUE_REF`: `repo#N` for an issue, `repo!N` for a merge request.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefKind {
    Issue,
    Mr,
}

pub fn parse_ref(issue_ref: &str) -> Option<(String, RefKind, u64)> {
    let at = issue_ref.rfind(['#', '!'])?;
    let number = issue_ref[at + 1..].parse().ok()?;
    let kind = if issue_ref.as_bytes()[at] == b'!' {
        RefKind::Mr
    } else {
        RefKind::Issue
    };
    let repo = &issue_ref[..at];
    (!repo.is_empty()).then(|| (repo.to_string(), kind, number))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refs_name_their_kind() {
        assert_eq!(
            parse_ref("kbve/workspace!1006"),
            Some(("kbve/workspace".to_string(), RefKind::Mr, 1006))
        );
        assert_eq!(parse_ref("a/b#3").map(|r| r.1), Some(RefKind::Issue));
        assert_eq!(parse_ref("handy-master"), None);
        assert_eq!(parse_ref("#3"), None);
    }
}
