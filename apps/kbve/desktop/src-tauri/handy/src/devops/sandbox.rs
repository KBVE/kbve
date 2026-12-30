//! Which container belongs to which session. A sandboxed start is noted in the git folder of its
//! worktree, and the note stays until Docker says that the container is gone.

use super::docker::{issue_number, sanitize_sensitive_data};
use super::docker_client::{self as docker, NoAnswer};
use super::tmux::{self, AgentMetadata, TmuxSession};
use std::path::{Path, PathBuf};
use std::process::Output;

const LABEL: &str = "handy.sandbox";
const NAMES: [&str; 2] = ["handy-sandbox-", "handy-support-sandbox-"];
const NOTES: &str = "handy-sandboxes";

/// One start of a sandbox. Its container's name is the next one's too on the same issue; `id` is not.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Sandbox {
    pub name: String,
    pub id: String,
}

impl Sandbox {
    pub fn of(name: &str, meta: &AgentMetadata) -> Self {
        Sandbox {
            name: name.to_string(),
            id: session_id(meta),
        }
    }

    /// One that no session runs.
    pub fn alone(name: &str) -> Self {
        Sandbox {
            name: name.to_string(),
            id: format!("{name}@{}", chrono::Utc::now().to_rfc3339()),
        }
    }

    pub fn label(&self) -> String {
        format!("{LABEL}={}", self.id)
    }

    /// `Err` when the container may still be there.
    pub fn remove(&self) -> Result<(), String> {
        let filter = format!("label={}", self.label());
        let gone = match listed(&["--filter", &filter]) {
            Err(NoAnswer::NotInstalled) => Ok(()),
            Err(e) => Err(e.to_string()),
            Ok(found) => found.and_then(|all| all.iter().try_for_each(Container::remove)),
        };
        gone.map_err(|why| format!("the sandbox {} may still run: {why}", self.name))
    }

    /// Written before the container is started, so that no container goes without its note.
    pub fn note(&self, worktree: &str) -> Result<(), String> {
        let dir = notes(worktree)?.ok_or_else(|| format!("{worktree} is not a git worktree"))?;
        std::fs::create_dir_all(&dir)
            .and_then(|()| std::fs::write(self.file(&dir), format!("{} {}", self.name, self.id)))
            .map_err(|e| format!("the sandbox could not be noted in {worktree}: {e}"))
    }

    fn forget(&self, worktree: &str) -> Result<(), String> {
        let Some(dir) = notes(worktree)? else {
            return Ok(());
        };
        match std::fs::remove_file(self.file(&dir)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }

    fn file(&self, dir: &Path) -> PathBuf {
        dir.join(self.id.replace('/', "_"))
    }
}

fn session_id(meta: &AgentMetadata) -> String {
    format!("{}@{}", meta.session, meta.started_at)
}

/// Where a worktree's notes are; `None` when there is no worktree.
fn notes(worktree: &str) -> Result<Option<PathBuf>, String> {
    let git = Path::new(worktree).join(".git");
    if git.is_dir() {
        return Ok(Some(git.join(NOTES)));
    }
    let said = match std::fs::read_to_string(&git) {
        Ok(said) => said,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", git.display())),
    };
    let dir = said.trim().strip_prefix("gitdir: ");
    let dir = dir.ok_or_else(|| format!("{} not understood", git.display()))?;
    Ok(Some(Path::new(worktree).join(dir).join(NOTES)))
}

/// The sandboxes started on a worktree and not known to be gone.
pub(super) fn noted(worktree: &str) -> Result<Vec<Sandbox>, String> {
    let Some(dir) = notes(worktree)? else {
        return Ok(vec![]);
    };
    let unread = |e: std::io::Error| format!("the sandboxes of {worktree} are not known: {e}");
    let files = match std::fs::read_dir(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        files => files.map_err(unread)?,
    };
    let mut all = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(file.map_err(unread)?.path()).map_err(unread)?;
        let (name, id) = text
            .split_once(' ')
            .ok_or_else(|| format!("a sandbox of {worktree} is noted without its name"))?;
        all.push(Sandbox {
            name: name.to_string(),
            id: id.to_string(),
        });
    }
    Ok(all)
}

/// The sandbox a session was started in, unless it is known to be gone.
pub(super) fn of_session(meta: &AgentMetadata) -> Result<Option<Sandbox>, String> {
    let Some(worktree) = &meta.worktree else {
        return Ok(None);
    };
    let id = session_id(meta);
    Ok(noted(worktree)?.into_iter().find(|s| s.id == id))
}

/// Removes the sandbox of a session. `Err` says which may still run, and why.
pub(super) fn end(meta: &AgentMetadata) -> Result<(), String> {
    let (Some(sandbox), Some(worktree)) = (of_session(meta)?, &meta.worktree) else {
        return Ok(());
    };
    sandbox.remove()?;
    sandbox.forget(worktree)
}

/// Removes every sandbox started on a worktree. While this fails, the worktree has to stay.
pub(super) fn clear(worktree: &str) -> Result<(), String> {
    for sandbox in noted(worktree)? {
        sandbox.remove()?;
        sandbox.forget(worktree)?;
    }
    Ok(())
}

/// Removes what is left of an issue's earlier sandboxes, before `name` is started for it, by the
/// session `own` if there is one yet. `Err` says why no sandbox can be started now.
pub(super) fn make_room(issue_ref: &str, name: &str, own: Option<&str>) -> Result<(), String> {
    let refused = |why: String| {
        format!("{issue_ref} was asked for with a sandbox, so nothing was started: {why}")
    };
    let number = issue_number(issue_ref);
    let containers = all()
        .map_err(|e| refused(e.to_string()))?
        .map_err(refused)?;
    let mut others = tmux::list_sessions()?;
    others.retain(|s| Some(s.name.as_str()) != own);
    for c in containers.iter().filter(|c| c.issue() == number) {
        match c.session(&others) {
            Some(s) if c.name == name => {
                return Err(refused(format!("{name} is the sandbox of {}", s.name)))
            }
            Some(_) => {}
            None => c.remove().map_err(refused)?,
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Container {
    pub docker_id: String,
    pub name: String,
    pub state: String,
    /// The [`Sandbox::id`] it was started with.
    pub id: String,
}

impl Container {
    pub fn issue(&self) -> Option<u32> {
        self.name.rsplit('-').next()?.parse().ok()
    }

    /// The session it belongs to: the one that started it, or, when no session is known to have,
    /// one on its issue.
    pub fn session<'a>(&self, sessions: &'a [TmuxSession]) -> Option<&'a TmuxSession> {
        let by_issue = self.id.is_empty() || self.id.starts_with(&format!("{}@", self.name));
        sessions.iter().find(|s| {
            s.metadata.as_ref().is_some_and(|m| {
                if by_issue {
                    let on = m.issue_ref.as_deref().and_then(issue_number);
                    on.is_some() && on == self.issue()
                } else {
                    session_id(m) == self.id
                }
            })
        })
    }

    /// By Docker's own id, since a new container may have taken the name.
    pub fn remove(&self) -> Result<(), String> {
        let out = docker::run(&["rm", "-f", &self.docker_id])?;
        let said = String::from_utf8_lossy(&out.stderr);
        if out.status.success() || said.contains("No such container") {
            return Ok(());
        }
        Err(sanitize_sensitive_data(said.trim()))
    }
}

/// Every container that handy names, running or not. The inner `Err` is a refusal by Docker.
pub(super) fn all() -> Result<Result<Vec<Container>, String>, NoAnswer> {
    let [own, support] = NAMES.map(|n| format!("name={n}"));
    let mut found = listed(&["--filter", &own, "--filter", &support])?;
    if let Ok(all) = &mut found {
        // Docker's filter matches anywhere in a name.
        all.retain(|c| NAMES.iter().any(|n| c.name.starts_with(n)));
    }
    Ok(found)
}

fn listed(filters: &[&str]) -> Result<Result<Vec<Container>, String>, NoAnswer> {
    docker::run(&listing(filters)).map(parsed)
}

fn listing<'a>(filters: &[&'a str]) -> Vec<&'a str> {
    let format = r#"{{.ID}}|{{.Names}}|{{.State}}|{{.Label "handy.sandbox"}}"#;
    let mut args = vec!["ps", "-a", "--format", format];
    args.extend(filters);
    args
}

fn parsed(out: Output) -> Result<Vec<Container>, String> {
    if !out.status.success() {
        let said = String::from_utf8_lossy(&out.stderr);
        return Err(sanitize_sensitive_data(said.trim()));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let rows = text.lines().filter(|l| !l.trim().is_empty());
    rows.map(|row| {
        let parts: Vec<&str> = row.splitn(4, '|').collect();
        let [docker_id, name, state, id] = parts[..] else {
            return Err(format!("container not understood: {row}"));
        };
        Ok(Container {
            docker_id: docker_id.to_string(),
            name: name.to_string(),
            state: state.to_string(),
            id: id.to_string(),
        })
    })
    .collect()
}

/// The container id, once a `docker run` that got no answer turns out to have started it.
pub(super) fn started_after_all(sandbox: &Sandbox) -> Result<String, String> {
    let filter = format!("label={}", sandbox.label());
    let may = |why: String| format!("the sandbox {} may still start: {why}", sandbox.name);
    let found = docker::look(&listing(&["--filter", &filter]))
        .map_err(|e| may(e.to_string()))
        .and_then(|out| parsed(out).map_err(may))?;
    let Some(c) = found.first() else {
        return Err(may("Docker did not answer in time".to_string()));
    };
    match c.state.as_str() {
        "running" => Ok(c.docker_id.clone()),
        "created" => {
            c.remove().map_err(may)?;
            Err(format!(
                "the sandbox {} did not start in time and was removed",
                sandbox.name
            ))
        }
        state => Err(format!(
            "the sandbox {} ({}) is {state} and was left as it is",
            sandbox.name, c.docker_id
        )),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::docker_client::stand_in::Docker;
    use super::super::tmux_client::stand_in::{StandIn, NEVER};
    use super::*;

    const NEW: &str = "2026-12-26T10:00:00+00:00";
    const OLD: &str = "2026-12-25T10:00:00+00:00";

    pub(crate) fn meta(worktree: &str, session: &str, started_at: &str) -> AgentMetadata {
        AgentMetadata {
            session: session.into(),
            issue_ref: Some("kbve/workspace#5".into()),
            repo: Some("kbve/workspace".into()),
            worktree: Some(worktree.into()),
            agent_type: "claude".into(),
            machine_id: "m".into(),
            started_at: started_at.into(),
        }
    }

    /// A folder with a `.git` of its own.
    pub(crate) fn tree() -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".git")).unwrap();
        let path = dir.path().to_str().unwrap().to_string();
        (dir, path)
    }

    /// A tmux with one session on `issue`, started at [`NEW`].
    fn one_session(name: &str, issue: &str) -> StandIn {
        StandIn::patient(&format!(
            "case \"$*\" in *list-sessions*) echo '{name}|||0|||1|||5|||6|||t|||claude';; \
*) echo 'HANDY_ISSUE_REF={issue}'; echo 'HANDY_STARTED_AT={NEW}';; esac"
        ))
    }

    fn removed(docker: &Docker) -> Vec<String> {
        let calls = docker.calls();
        let rm = calls.iter().filter_map(|c| c.split_once(" rm -f "));
        rm.map(|(_, id)| id.to_string()).collect()
    }

    #[test]
    fn a_note_goes_only_once_docker_says_the_sandbox_is_gone() {
        let (_dir, path) = tree();
        let sandbox = Sandbox::of("handy-sandbox-5", &meta(&path, "handy-issue-5-1", NEW));
        sandbox.note(&path).unwrap();
        for plays in [
            NEVER,
            "echo 'Cannot connect to the Docker daemon' >&2; exit 1",
            "[ \"$1\" = ps ] && echo 'c1|handy-sandbox-5|running|x' || { echo busy >&2; exit 1; }",
            "[ \"$1\" = ps ] && echo 'c1|handy-sandbox-5|removing|x' || \
{ echo 'removal of container c1 is already in progress' >&2; exit 1; }",
        ] {
            let _docker = Docker::new(plays);
            let why = clear(&path).unwrap_err();
            assert!(why.contains("handy-sandbox-5 may still run"), "{why}");
            assert_eq!(noted(&path), Ok(vec![sandbox.clone()]));
        }
        let docker = Docker::new("[ \"$1\" != ps ] || echo 'c1|handy-sandbox-5|running|x'");
        assert_eq!(clear(&path), Ok(()));
        assert_eq!(removed(&docker), ["c1"]);
        assert_eq!(noted(&path), Ok(vec![]));
    }

    #[test]
    fn only_a_docker_that_is_not_installed_has_no_containers() {
        let sandbox = Sandbox::alone("handy-sandbox-5");
        let docker = Docker::new("");
        docker.uninstall();
        assert_eq!(sandbox.remove(), Ok(()));
        let why = make_room("kbve/workspace#5", "handy-sandbox-5", None).unwrap_err();
        assert!(why.contains("not installed"), "{why}");
        let docker = Docker::new("");
        docker.forbid();
        assert!(sandbox.remove().unwrap_err().contains("did not run"));
    }

    #[test]
    fn an_earlier_sessions_container_is_not_the_one_of_the_session_on_the_issue() {
        let _tmux = one_session("handy-issue-5-2", "kbve/workspace#5");
        let docker = Docker::new(NEVER);
        assert!(super::super::docker::cleanup_orphaned_containers().is_err());
        drop(docker);
        let docker = Docker::new(&format!(
            "[ \"$1\" != ps ] || {{ echo 'left|handy-sandbox-5|running|handy-issue-5-1@{OLD}'
echo 'again|handy-support-sandbox-5|running|handy-issue-5-2@{OLD}'
echo 'own|handy-sandbox-5|running|handy-issue-5-2@{NEW}'
echo 'unlabelled|handy-sandbox-5|running|'
echo 'other|handy-sandbox-6|exited|'; }}"
        ));
        let done = super::super::docker::cleanup_orphaned_containers().unwrap();
        assert_eq!((done.found, done.removed), (3, 3));
        assert_eq!(removed(&docker), ["left", "again", "other"]);
    }

    #[test]
    fn room_is_made_only_when_docker_answers_and_never_at_another_sessions_cost() {
        let lists = "[ \"$1\" != ps ] || echo 'left|handy-sandbox-5|exited|handy-issue-5-1@x'";
        let own =
            format!("[ \"$1\" != ps ] || echo 'own|handy-sandbox-5|running|handy-issue-5-2@{NEW}'");
        let room = || make_room("kbve/workspace#5", "handy-sandbox-5", None);
        let docker = Docker::new(lists);
        {
            let _tmux = one_session("handy-issue-5-2", "kbve/other#5");
            assert_eq!(room(), Ok(()));
            assert_eq!(removed(&docker), ["left"]);
            docker.plays(&own);
            assert!(room()
                .unwrap_err()
                .contains("is the sandbox of handy-issue-5-2"));
            assert_eq!(removed(&docker), ["left"]);
            docker.plays("[ \"$1\" = ps ] && echo 'left|handy-sandbox-5|exited|' || exit 1");
        }
        let _tmux = StandIn::patient("exit 1");
        assert!(room().unwrap_err().contains("nothing was started"));
        docker.plays(NEVER);
        assert!(room().unwrap_err().contains("Docker is not answering"));
    }

    #[test]
    fn a_container_that_only_has_handys_name_inside_its_own_is_left_alone() {
        let _tmux = one_session("handy-issue-6-1", "kbve/workspace#6");
        let docker = Docker::new(
            "[ \"$1\" != ps ] || { echo 'b1|backup-handy-sandbox-5|running|'
echo 'b2|my-handy-support-sandbox-5|exited|'
echo 'left|handy-sandbox-5|exited|'
echo 'support|handy-support-sandbox-5|exited|'; }",
        );
        let room = make_room("kbve/workspace#5", "handy-sandbox-5", None);
        assert_eq!(room, Ok(()));
        assert_eq!(removed(&docker), ["left", "support"]);
        let done = super::super::docker::cleanup_orphaned_containers().unwrap();
        assert_eq!((done.found, done.removed), (2, 2));
        assert_eq!(removed(&docker), ["left", "support", "left", "support"]);
    }

    #[test]
    fn a_support_worker_leaves_the_sandbox_of_the_issues_own_worker() {
        let support = "handy-support-merge-5";
        let _tmux = StandIn::patient(&format!(
            "case \"$*\" in *list-sessions*) for s in handy-issue-5-2 {support}; do \
echo \"$s|||0|||1|||5|||6|||t|||claude\"; done;; \
*) echo 'HANDY_ISSUE_REF=kbve/workspace#5'; echo 'HANDY_STARTED_AT={NEW}';; esac"
        ));
        let room = || make_room("kbve/workspace#5", "handy-support-sandbox-5", Some(support));
        let docker = Docker::new("");
        for workers in [&format!("handy-issue-5-2@{NEW}"), ""] {
            docker.plays(&format!(
                "[ \"$1\" != ps ] || {{ echo 'own|handy-sandbox-5|running|{workers}'
echo 'left|handy-support-sandbox-5|exited|{support}@{OLD}'; }}"
            ));
            assert_eq!(room(), Ok(()));
        }
        assert_eq!(removed(&docker), ["left", "left"]);
        docker.plays(&format!(
            "[ \"$1\" != ps ] || echo 'c|handy-support-sandbox-5|running|handy-issue-5-2@{NEW}'"
        ));
        let why = room().unwrap_err();
        assert!(why.contains("is the sandbox of handy-issue-5-2"), "{why}");
        assert_eq!(removed(&docker).len(), 2);
    }
}
