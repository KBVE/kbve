//! The node an app holds. Answers arrive on other threads and are taken in `process`.

use std::{
    path::Path,
    sync::mpsc::{Receiver, Sender, channel},
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use bevy_supa::supabase::{
    Session, SupabaseConfig, SupabaseError, authorize_url_pkce, callback_code, exchange_code,
    new_verifier, refresh_session, sign_out_here,
};
use godot::prelude::*;

use crate::{
    KBVE_ANON_KEY, KBVE_URL,
    kept::{Kept, Pending, now},
    loopback::{self, Door},
};

/// Seconds between tries when a refresh did not get through.
const AGAIN: f64 = 60.0;

/// Each answer says what it answers, since the driver may have moved on.
enum Heard {
    Returned(u64, Option<String>),
    SignedIn(u64, Result<Session, SupabaseError>),
    /// With the token that was spent for it.
    Refreshed(String, Result<Session, SupabaseError>),
}

/// The KBVE account of whoever uses the app.
#[derive(GodotClass)]
#[class(base = Node)]
pub struct KbveAuth {
    base: Base<Node>,
    config: SupabaseConfig,
    kept: Kept,
    tell: Sender<Heard>,
    heard: Receiver<Heard>,
    door: Option<Door>,
    attempt: u64,
    /// Codes of this attempt the server has not answered.
    trading: u32,
    refreshing: bool,
    wait: f64,
}

#[godot_api]
impl INode for KbveAuth {
    fn init(base: Base<Node>) -> Self {
        let (tell, heard) = channel();
        Self {
            base,
            config: SupabaseConfig::new(KBVE_URL, KBVE_ANON_KEY),
            kept: Kept::default(),
            tell,
            heard,
            door: None,
            attempt: 0,
            trading: 0,
            refreshing: false,
            wait: 0.0,
        }
    }

    fn process(&mut self, delta: f64) {
        while let Ok(heard) = self.heard.try_recv() {
            self.hear(heard);
        }
        self.wait -= delta;
        if self.wait <= 0.0 && !self.refreshing {
            self.wait = AGAIN;
            self.refresh();
        }
    }
}

#[godot_api]
impl KbveAuth {
    /// Signed in, signed out, or a new token.
    #[signal]
    fn changed();

    #[signal]
    fn failed(why: GString);

    /// Reads the account kept in `dir`, a directory only this app can read.
    #[func]
    fn open(&mut self, dir: GString) {
        self.kept = Kept::open(Path::new(&dir.to_string()));
        self.wait = 0.0;
        let code = self
            .kept
            .pending
            .as_ref()
            .filter(|p| p.is_live())
            .and_then(|p| p.code.clone());
        if let Some(code) = code {
            self.trade(&code);
        }
    }

    /// Another project than KBVE's own, a local stack say.
    #[func]
    fn point_at(&mut self, url: GString, anon_key: GString) {
        self.config = SupabaseConfig::new(url.to_string(), anon_key.to_string());
    }

    /// Starts a sign-in and gives the page to open. With no `app_link`, the
    /// browser returns to a port on this machine.
    #[func]
    fn begin(&mut self, provider: GString, app_link: GString) -> GString {
        self.drop_attempt();
        let attempt = self.attempt;
        let redirect_to = if app_link.is_empty() {
            let tell = self.tell.clone();
            match loopback::open(move |url| drop(tell.send(Heard::Returned(attempt, url)))) {
                Ok(door) => self.door.insert(door).redirect_to.clone(),
                Err(e) => return self.fail(&format!("no way back from the browser: {e}")),
            }
        } else {
            app_link.to_string()
        };
        let verifier = match new_verifier() {
            Ok(v) => v,
            Err(e) => return self.fail(&e.to_string()),
        };
        let url = authorize_url_pkce(&self.config, &provider.to_string(), &redirect_to, &verifier);
        self.kept.pending = Some(Pending {
            verifier,
            redirect_to,
            since: now(),
            refused: false,
            code: None,
        });
        self.save();
        (&url).into()
    }

    /// Takes an address the browser came back to. Any app can send us a link, so
    /// one that does not work leaves the sign-in open for the real one.
    #[func]
    fn finish(&mut self, url: GString) -> bool {
        let url = url.to_string();
        if url == self.kept.last_link
            || !self.kept.pending.as_ref().is_some_and(|p| p.answers(&url))
        {
            return false;
        }
        let code = callback_code(&url);
        self.kept.last_link = url;
        match code {
            Ok(code) => {
                if let Some(pending) = &mut self.kept.pending {
                    pending.code = Some(code.clone());
                }
                self.save();
                self.trade(&code);
            }
            Err(e) => self.refused(&e),
        }
        true
    }

    #[func]
    fn is_waiting(&self) -> bool {
        self.trading > 0
            || self
                .kept
                .pending
                .as_ref()
                .is_some_and(|p| p.is_live() && !p.refused)
    }

    /// Gives up on a sign-in, also on one the server is about to answer.
    #[func]
    fn forget(&mut self) {
        self.drop_attempt();
        self.save();
    }

    /// Signed out here at once, and on the server when it can be reached.
    #[func]
    fn sign_out(&mut self) {
        if let Some(session) = self.kept.session.take() {
            // A refresh on its way is ended by its answer.
            if !(self.refreshing && session.is_expired()) {
                self.end(session);
            }
        }
        self.forget();
        self.signals().changed().emit();
    }

    /// Stays true with no network: the account is known, its token may be old.
    #[func]
    fn is_signed_in(&self) -> bool {
        self.kept.session.is_some()
    }

    /// The KBVE username, else what the provider calls them.
    #[func]
    fn display_name(&self) -> GString {
        self.kept
            .session
            .as_ref()
            .map_or_else(GString::new, |s| (&name_of(s)).into())
    }

    /// `username` (empty without a KBVE one), `email`, `since` (YYYY-MM-DD),
    /// `providers`, and `online`: whether the server knows this session right now.
    #[func]
    fn details(&self) -> VarDictionary {
        let Some(s) = &self.kept.session else {
            return VarDictionary::new();
        };
        let since = s.user.created_at.as_deref().unwrap_or_default();
        let providers: PackedStringArray = providers_of(s).iter().map(GString::from).collect();
        vdict! {
            "username" => claims_of(s)["kbve_username"].as_str().unwrap_or_default(),
            "email" => s.user.email.as_deref().unwrap_or_default(),
            "since" => since.get(..10).unwrap_or_default(),
            "providers" => &providers,
            "online" => !s.is_expired(),
        }
    }

    #[func]
    fn user_id(&self) -> GString {
        self.kept
            .session
            .as_ref()
            .map_or_else(GString::new, |s| (&s.user.id).into())
    }

    /// Empty when there is none that still works.
    #[func]
    fn access_token(&self) -> GString {
        let live = self.kept.session.as_ref().filter(|s| !s.is_expired());
        live.map_or_else(GString::new, |s| (&s.access_token).into())
    }

    fn drop_attempt(&mut self) {
        self.attempt += 1;
        self.trading = 0;
        self.door = None;
        self.kept.pending = None;
    }

    fn trade(&mut self, code: &str) {
        let Some(pending) = &self.kept.pending else {
            return;
        };
        self.trading += 1;
        let (tell, attempt) = (self.tell.clone(), self.attempt);
        exchange_code(&self.config, code, &pending.verifier, move |r| {
            drop(tell.send(Heard::SignedIn(attempt, r)))
        });
    }

    fn refused(&mut self, why: &SupabaseError) {
        if let Some(pending) = &mut self.kept.pending {
            pending.refused = true;
            pending.code = None;
        }
        self.save();
        self.fail(&why.to_string());
    }

    /// Ends one session on the server; the person's others go on.
    fn end(&self, session: Session) {
        if !session.is_expired() {
            return sign_out_here(&self.config, &session.access_token, |_| {});
        }
        let config = self.config.clone();
        refresh_session(&self.config, &session.refresh_token, move |r| {
            if let Ok(session) = r {
                sign_out_here(&config, &session.access_token, |_| {});
            }
        });
    }

    fn refresh(&mut self) {
        if let Some(session) = self.kept.session.as_ref().filter(|s| s.is_expired()) {
            self.refreshing = true;
            let (tell, spent) = (self.tell.clone(), session.refresh_token.clone());
            refresh_session(&self.config, &session.refresh_token, move |r| {
                drop(tell.send(Heard::Refreshed(spent, r)))
            });
        }
    }

    fn hear(&mut self, heard: Heard) {
        match heard {
            Heard::Returned(attempt, _) if attempt != self.attempt => {}
            Heard::Returned(_, Some(url)) => {
                self.finish((&url).into());
            }
            Heard::Returned(_, None) => {
                let waited = self.is_waiting();
                self.forget();
                if waited {
                    self.fail("the browser did not come back in time");
                }
            }
            Heard::SignedIn(attempt, Ok(session)) if attempt != self.attempt => self.end(session),
            Heard::SignedIn(attempt, Err(_)) if attempt != self.attempt => {}
            Heard::SignedIn(_, Ok(session)) => {
                self.drop_attempt();
                if let Some(old) = self.kept.session.take() {
                    self.end(old);
                }
                self.keep(Some(session));
            }
            Heard::SignedIn(_, Err(e)) => {
                self.trading -= 1;
                if self.trading == 0 {
                    self.refused(&e);
                }
            }
            Heard::Refreshed(spent, result) => {
                self.refreshing = false;
                let ours = self
                    .kept
                    .session
                    .as_ref()
                    .is_some_and(|s| s.refresh_token == spent);
                match result {
                    Ok(session) if ours => self.keep(Some(session)),
                    Ok(session) => self.end(session),
                    Err(e) if ours && ends_the_session(&e) => self.keep(None),
                    Err(_) => {}
                }
            }
        }
    }

    fn keep(&mut self, session: Option<Session>) {
        self.kept.session = session;
        self.save();
        self.signals().changed().emit();
    }

    fn save(&mut self) {
        if let Err(e) = self.kept.save() {
            godot_warn!("the KBVE account was not saved: {e}");
        }
    }

    fn fail(&mut self, why: &str) -> GString {
        self.signals().failed().emit(why);
        GString::new()
    }
}

/// Only GoTrue's own word on the token: a gateway in front of it can refuse too,
/// and no signal in a parking garage is not a refusal.
fn ends_the_session(e: &SupabaseError) -> bool {
    let SupabaseError::HttpError {
        status: 400..=404,
        message,
    } = e
    else {
        return false;
    };
    let body: serde_json::Value = serde_json::from_str(message).unwrap_or_default();
    matches!(
        body["error_code"].as_str(),
        Some(
            "refresh_token_not_found"
                | "refresh_token_already_used"
                | "session_not_found"
                | "session_expired"
                | "user_not_found"
                | "user_banned"
        )
    )
}

fn providers_of(session: &Session) -> Vec<String> {
    let meta = &session.user.app_metadata;
    let all = meta["providers"].as_array().cloned();
    all.unwrap_or_else(|| vec![meta["provider"].clone()])
        .iter()
        .filter_map(|p| p.as_str().map(str::to_owned))
        .collect()
}

fn claims_of(session: &Session) -> serde_json::Value {
    session
        .access_token
        .split('.')
        .nth(1)
        .and_then(|p| URL_SAFE_NO_PAD.decode(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn name_of(session: &Session) -> String {
    let claims = claims_of(session);
    let meta = &session.user.user_metadata;
    [
        &claims["kbve_username"],
        &meta["user_name"],
        &meta["full_name"],
        &meta["name"],
    ]
    .into_iter()
    .filter_map(|v| v.as_str())
    .find(|s| !s.is_empty())
    .map(str::to_owned)
    .or_else(|| session.user.email.clone())
    .unwrap_or_else(|| "KBVE account".to_owned())
}

#[cfg(test)]
mod tests {
    use bevy_supa::supabase::SupabaseUser;

    use super::*;

    fn session(claims: &str, meta: serde_json::Value) -> Session {
        Session {
            access_token: format!("h.{}.s", URL_SAFE_NO_PAD.encode(claims)),
            refresh_token: "r".into(),
            token_type: "bearer".into(),
            expires_in: 3600,
            expires_at: None,
            user: SupabaseUser {
                email: Some("a@b.c".into()),
                user_metadata: meta,
                ..SupabaseUser::default()
            },
        }
    }

    #[test]
    fn the_kbve_name_comes_first_then_the_provider_then_the_email() {
        let meta = serde_json::json!({ "full_name": "Ann Driver" });
        assert_eq!(
            name_of(&session(r#"{"kbve_username":"ann"}"#, meta.clone())),
            "ann"
        );
        assert_eq!(
            name_of(&session(r#"{"kbve_username":""}"#, meta)),
            "Ann Driver"
        );
        assert_eq!(
            name_of(&session("not json", serde_json::Value::Null)),
            "a@b.c"
        );
    }

    #[test]
    fn every_linked_provider_is_named() {
        let mut s = session("{}", serde_json::Value::Null);
        assert!(providers_of(&s).is_empty());
        s.user.app_metadata = serde_json::json!({ "provider": "github" });
        assert_eq!(providers_of(&s), ["github"]);
        s.user.app_metadata =
            serde_json::json!({ "provider": "github", "providers": ["github", "discord"] });
        assert_eq!(providers_of(&s), ["github", "discord"]);
    }

    #[test]
    fn only_a_refusal_signs_out() {
        let http = |status, message: &str| SupabaseError::HttpError {
            status,
            message: message.into(),
        };
        assert!(ends_the_session(&http(
            400,
            r#"{"code":400,"error_code":"refresh_token_not_found"}"#
        )));
        assert!(!ends_the_session(&http(403, "<html>blocked</html>")));
        assert!(!ends_the_session(&http(
            401,
            r#"{"message":"No API key found in request"}"#
        )));
        assert!(!ends_the_session(&http(503, "")));
        assert!(!ends_the_session(&SupabaseError::NetworkError(
            "offline".into()
        )));
    }
}
