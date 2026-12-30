mod admin;
mod ci;
mod dungeon;
pub(crate) mod gh;
pub(crate) mod github_board;
pub(crate) mod gl;
mod health;
mod mail;
mod mc;
pub(crate) mod palworld;
mod ping;
mod skills;
mod status;
mod windmill;

use crate::discord::bot::{Data, Error};

/// Returns all slash commands for registration with Discord.
pub fn all() -> Vec<poise::Command<Data, Error>> {
    vec![
        ping::ping(),
        status::status(),
        health::health(),
        admin::restart(),
        admin::cleanup(),
        dungeon::dungeon(),
        palworld::palworld_online(),
        github_board::github(),
        gh::gh(),
        gl::gl(),
        skills::skills(),
        windmill::wm(),
        mail::mail(),
        mc::mc(),
        ci::ci(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subcommand_names(cmd: &poise::Command<Data, Error>) -> Vec<&str> {
        cmd.subcommands.iter().map(|c| c.name.as_str()).collect()
    }

    #[test]
    fn gh_keeps_its_subcommands() {
        let cmd = gh::gh();
        assert_eq!(cmd.name, "gh");
        assert_eq!(subcommand_names(&cmd), ["view", "claim"]);
    }

    #[test]
    fn github_keeps_its_subcommands() {
        let cmd = github_board::github();
        assert_eq!(cmd.name, "github");
        assert_eq!(
            subcommand_names(&cmd),
            [
                "noticeboard",
                "taskboard",
                "issues",
                "pulls",
                "repo",
                "commits",
                "view",
                "create",
                "close",
                "reopen",
                "comment",
                "assign",
                "unassign",
                "search",
                "labels",
                "comments",
                "workflows",
                "dispatch",
                "merge",
            ]
        );
    }

    #[test]
    fn gh_and_github_are_registered() {
        let names: Vec<_> = all().into_iter().map(|c| c.name).collect();
        assert!(names.iter().any(|n| n == "gh"));
        assert!(names.iter().any(|n| n == "github"));
    }
}
