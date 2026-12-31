//! Steam, for the build shipped through it: who the player is, as a ticket the
//! door asks Steam's Web API about. Without a Steam client to talk to, the game
//! plays on as a guest.
//!
//! A run outside Steam relaunches through it unless a `steam_appid.txt`
//! holding the app id is in the directory the binary is run from, which is how
//! a local run works.

use std::sync::{Arc, Mutex, PoisonError};

use bevy::prelude::*;
use crossbeam_channel::{Receiver, Sender, bounded};
use steamworks::{AuthTicket, CallbackHandle, Client, TicketForWebApiResponse};

use super::admission::SteamTicket;

/// The demo, which the Steam build ships as first; the store app is
/// [`crate::facts::STEAM_FULL`].
pub const APP_ID: u32 = crate::facts::STEAM_DEMO;

/// The door verifies against the same string; a ticket made for another
/// identity is refused there.
const IDENTITY: &str = "rareicon";

/// Before the app is built: a relaunch means this process should end without
/// opening a window.
pub fn relaunched() -> bool {
    steamworks::restart_app_if_necessary(steamworks::AppId(APP_ID))
}

#[derive(Resource)]
pub struct Steam {
    client: Client,
    asked: Arc<Mutex<Asked>>,
    _answered: CallbackHandle,
}

#[derive(Default)]
struct Asked {
    ticket: Option<AuthTicket>,
    waiting: Option<Sender<SteamTicket>>,
}

impl Steam {
    /// A fresh ticket per knock, the last one cancelled: a retry may come
    /// long after the first, and a ticket outlives nothing it was asked for.
    /// A failed ticket drops the sender, so the knock stops waiting at once.
    pub fn ask(&self) -> Receiver<SteamTicket> {
        let (tx, rx) = bounded(1);
        let user = self.client.user();
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(old) = asked.ticket.take() {
            user.cancel_authentication_ticket(old);
        }
        asked.ticket = Some(user.authentication_session_ticket_for_webapi(IDENTITY));
        asked.waiting = Some(tx);
        rx
    }
}

pub struct SteamPlugin;

impl Plugin for SteamPlugin {
    fn build(&self, app: &mut App) {
        let client = match Client::init() {
            Ok(client) => client,
            Err(error) => {
                warn!("no steam ({error}); playing as a guest");
                return;
            }
        };
        // What Steam says this is running as, and so what the door verifies
        // against -- not `APP_ID`, since a Playtest runs under its own.
        let id = client.utils().app_id().0;
        let asked = Arc::new(Mutex::new(Asked::default()));
        let answered = client.register_callback({
            let asked = asked.clone();
            move |answer: TicketForWebApiResponse| answer_with(&asked, id, answer)
        });
        info!("steam is running app {id}");
        super::lobby::install(app, &client);
        app.insert_resource(Steam {
            client,
            asked,
            _answered: answered,
        })
        .add_systems(First, pump);
    }
}

/// Only the ticket last asked for: an older one landing late was cancelled.
fn answer_with(asked: &Mutex<Asked>, app: u32, answer: TicketForWebApiResponse) {
    let mut asked = asked.lock().unwrap_or_else(PoisonError::into_inner);
    if asked.ticket != Some(answer.ticket_handle) {
        return;
    }
    let Some(waiting) = asked.waiting.take() else {
        return;
    };
    if let Err(error) = answer.result {
        warn!("steam made no ticket ({error}); knocking without one");
        return;
    }
    let len = usize::try_from(answer.ticket_len)
        .unwrap_or(0)
        .min(answer.ticket.len());
    let _ = waiting.send(SteamTicket {
        hex: hex(&answer.ticket[..len]),
        app,
    });
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn pump(steam: Res<Steam>) {
    steam.client.run_callbacks();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ticket_goes_as_lowercase_hex() {
        assert_eq!(hex(&[0x00, 0x0f, 0xab, 0xff]), "000fabff");
    }
}
