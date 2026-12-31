//! What outlives the process: the session, and a sign-in the browser has not answered.

use std::{
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use bevy_supa::supabase::Session;
use serde::{Deserialize, Serialize};

/// Android may end the app while the browser is in front, so this is on disk.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pending {
    pub verifier: String,
    pub redirect_to: String,
    /// Unix seconds.
    pub since: u64,
    /// A link came back and did not work. The real one may still come.
    #[serde(default)]
    pub refused: bool,
    /// The code being traded, for a try again if the app ends meanwhile.
    #[serde(default)]
    pub code: Option<String>,
}

impl Pending {
    pub fn is_live(&self) -> bool {
        now().saturating_sub(self.since) < 900
    }

    pub fn answers(&self, url: &str) -> bool {
        let rest = url.strip_prefix(self.redirect_to.as_str());
        self.is_live() && rest.is_some_and(|rest| rest.starts_with(['?', '#']))
    }
}

pub fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.unwrap_or_default().as_secs()
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub session: Option<Session>,
    pub pending: Option<Pending>,
    /// The last link taken. Android hands an old one over again on a relaunch.
    pub last_link: String,
    #[serde(skip)]
    file: PathBuf,
}

impl Kept {
    /// Unreadable is the same as signed out.
    pub fn open(dir: &Path) -> Self {
        let file = dir.join("kbve_account.json");
        let mut kept: Kept = fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        kept.file = file;
        kept
    }

    pub fn save(&self) -> io::Result<()> {
        if self.session.is_none() && self.pending.is_none() && self.last_link.is_empty() {
            return match fs::remove_file(&self.file) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let part = self.file.with_extension("part");
        let _ = fs::remove_file(&part);
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut out = options.open(&part)?;
        out.write_all(&serde_json::to_vec(self)?)?;
        out.sync_all()?;
        fs::rename(part, &self.file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waiting_sign_in_survives_and_signing_out_leaves_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut kept = Kept::open(dir.path());
        kept.pending = Some(Pending {
            verifier: "v".into(),
            redirect_to: "kbve://app".into(),
            since: now(),
            refused: false,
            code: None,
        });
        kept.save().unwrap();
        let mut again = Kept::open(dir.path());
        assert_eq!(again.pending, kept.pending);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&again.file).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "nobody else reads it");
        }
        again.pending = None;
        again.save().unwrap();
        assert!(!again.file.exists());
    }

    #[test]
    fn only_a_link_to_this_sign_in_in_its_time_answers_it() {
        let mut p = Pending {
            verifier: "v".into(),
            redirect_to: "kbve://app/cb".into(),
            since: now(),
            refused: true,
            code: None,
        };
        assert!(
            p.answers("kbve://app/cb?code=x"),
            "a forged refusal does not close it"
        );
        assert!(!p.answers("kbve://app/cbx?code=x") && !p.answers("kbve://other/cb?code=x"));
        p.since = now() - 901;
        assert!(!p.answers("kbve://app/cb?code=x"));
    }

    #[test]
    fn a_broken_file_is_signed_out() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("kbve_account.json"), "{").unwrap();
        assert!(Kept::open(dir.path()).session.is_none());
    }
}
