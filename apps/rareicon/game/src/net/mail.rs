//! Herbmail for a player the server took as signed in, asked of
//! `services/mail` with their own session: the page's in a browser, the
//! held [`Credential`] on a desktop. Only dialled sessions get it; a hosted
//! world has nobody's session behind it and keeps the stub.

use bevy::prelude::*;

use super::admission::Credential;
use super::connect::Me;
use crate::mail::{Ask, Back, Mailbox, Post, Stub, wire};

pub struct NetMailPlugin;

impl Plugin for NetMailPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            switch.before(crate::mail::Deliver).run_if(
                not(in_state(crate::front::Way::Alone))
                    .and_then(not(in_state(crate::front::Way::Lobby))),
            ),
        );
    }
}

/// `Some((token, username))` while herbmail is the mailbox; the browser's
/// token is the page's, so it is `None` there.
type Holding = Option<(Option<String>, String)>;

fn switch(
    me: Option<Res<Me>>,
    credential: Option<Res<Credential>>,
    mut holding: Local<Holding>,
    mut post: ResMut<Post>,
) {
    let signed_in = me.filter(|me| !me.0.guest).map(|me| me.0.name.clone());
    let wants: Holding = match signed_in {
        None => None,
        Some(name) if cfg!(target_arch = "wasm32") => Some((None, name)),
        Some(name) => credential
            .and_then(|held| held.0.clone())
            .map(|token| (Some(token), name)),
    };
    if wants == *holding {
        return;
    }
    *holding = wants.clone();
    match wants {
        Some((token, owner)) => {
            info!("letters are herbmail's");
            post.switch(Box::new(Herb { token, owner }));
        }
        None => post.switch(Box::new(Stub::default())),
    }
}

struct Herb {
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    token: Option<String>,
    owner: String,
}

impl Mailbox for Herb {
    fn owner(&self) -> Option<&str> {
        Some(&self.owner)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn ask(&mut self, ask: Ask, back: Back) {
        let token = self.token.clone();
        // A thread of its own, as `admission` knocks: ureq blocks, and a slow
        // post would otherwise hold a pool worker the world is built on.
        std::thread::spawn(move || {
            let got = fetch(&wire::call(&ask), token.as_deref());
            back.answer(wire::heard(
                &ask,
                got.as_ref().map(|(status, body)| (*status, body.as_str())),
            ));
        });
    }

    #[cfg(target_arch = "wasm32")]
    fn ask(&mut self, ask: Ask, back: Back) {
        wasm_bindgen_futures::spawn_local(async move {
            let call = wire::call(&ask);
            let got = crate::page::mail(call.method, &call.path, call.body).await;
            back.answer(wire::heard(
                &ask,
                got.as_ref().map(|(status, body)| (*status, body.as_str())),
            ));
        });
    }
}

#[cfg(not(target_arch = "wasm32"))]
const TIMEOUT_SECS: u64 = 20;

#[cfg(not(target_arch = "wasm32"))]
fn base() -> String {
    std::env::var("RAREICON_MAIL_URL")
        .ok()
        .map(|url| url.trim().trim_end_matches('/').to_string())
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| "https://rareicon.com/mail".into())
}

#[cfg(not(target_arch = "wasm32"))]
fn fetch(call: &wire::Call, token: Option<&str>) -> Option<(u16, String)> {
    let token = token?;
    let request = ureq::request(call.method, &format!("{}{}", base(), call.path))
        .timeout(std::time::Duration::from_secs(TIMEOUT_SECS))
        .set("Authorization", &format!("Bearer {token}"));
    let answered = match &call.body {
        Some(body) => request
            .set("Content-Type", "application/json")
            .send_string(body),
        None => request.call(),
    };
    Some(match answered {
        Ok(response) => (
            response.status(),
            response.into_string().unwrap_or_default(),
        ),
        Err(ureq::Error::Status(status, response)) => {
            (status, response.into_string().unwrap_or_default())
        }
        Err(error) => {
            warn!("the post could not be reached: {error}");
            (0, String::new())
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mail::{Heard, MailPlugin};
    use mmorpg_net::JoinAccepted;

    fn joined(guest: bool) -> Me {
        Me(JoinAccepted {
            player_id: 1,
            name: "h0lybyte".into(),
            guest,
        })
    }

    fn switches(app: &mut App) -> usize {
        app.world_mut()
            .resource_mut::<Messages<Heard>>()
            .drain()
            .filter(|heard| *heard == Heard::Switched)
            .count()
    }

    #[test]
    fn only_a_signed_in_session_with_a_token_reads_herbmail() {
        let mut app = App::new();
        app.add_plugins((MailPlugin, NetMailPlugin))
            .init_resource::<Time<Real>>()
            .insert_resource(Credential(Some("jwt".into())));
        app.update();
        assert_eq!(switches(&mut app), 0, "a session nobody joined switched");

        app.insert_resource(joined(true));
        app.update();
        assert_eq!(switches(&mut app), 0, "a guest got herbmail");

        app.insert_resource(joined(false));
        app.update();
        assert_eq!(switches(&mut app), 1);
        app.update();
        assert_eq!(switches(&mut app), 0, "the same session switched twice");

        app.world_mut().remove_resource::<Me>();
        app.update();
        assert_eq!(switches(&mut app), 1, "a dropped session kept herbmail");
    }

    #[test]
    fn a_signed_in_desktop_without_a_token_keeps_the_stub() {
        let mut app = App::new();
        app.add_plugins((MailPlugin, NetMailPlugin))
            .init_resource::<Time<Real>>()
            .insert_resource(Credential(None))
            .insert_resource(joined(false));
        app.update();
        assert_eq!(switches(&mut app), 0);
    }
}
