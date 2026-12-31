//! Signing in on a desktop.
//!
//! The browser has a page to sign in on and the page owns the session. A
//! desktop build has neither, so this module is both: it sends the player to
//! their provider in whatever browser they already use, catches the answer on
//! a loopback socket, and puts the resulting token in
//! [`super::admission::Credential`] -- which is the same seam the page fills,
//! and the same seam a Steam build will fill from an auth ticket.
//!
//! # Why a loopback socket
//!
//! GoTrue answers an authorize request by redirecting to a URL of our
//! choosing with the tokens in the fragment. A desktop application has no URL,
//! so it borrows one: a listener on `127.0.0.1` on a port the operating system
//! picks, alive for one sign-in and closed after it. No custom URL scheme to
//! register with three operating systems, and nothing that survives the
//! process.
//!
//! A fragment is never sent to a server, which is the wrinkle. The page served
//! on that socket exists to read its own fragment and ask for it back as a
//! query string, which is the only way the tokens cross from the browser into
//! this process.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};

use bevy::prelude::*;
use bevy_supa::{AuthEvent, SupaAuthPlugin, SupabaseAuth};
use crossbeam_channel::{Receiver, TryRecvError, bounded};
use kbve_i18n::I18n;

use super::admission::Credential;
use super::status::Status;

/// The same project the site signs players in against; see
/// `web/astro/src/lib/supa.ts`. Overridable because a developer pointing at a
/// local stack should not have to rebuild.
const SUPABASE_URL: &str = "https://supabase.kbve.com";

/// Public by design: the anon key identifies the project, it does not
/// authorize anything. The same string is served to every visitor of the site.
const SUPABASE_ANON_KEY: &str = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJyb2xlIjoiYW5vbiIsImlzcyI6InN1cGFiYXNlIiwiaWF0IjoxNzU1NDAzMjAwLCJleHAiOjE5MTMxNjk2MDB9.oietJI22ZytbghFywvdYMSJp7rcsBdBYbcciJxeGWrg";

/// How long the loopback listener waits for a player who may be typing a
/// password, approving a prompt, or finding the tab they left open.
const WAIT_SECS: u64 = 300;

/// Which provider a bare sign-in uses. Discord because that is where this
/// game's players already are.
const DEFAULT_PROVIDER: &str = "discord";

/// What a player presses to sign in. Out of the way of the bound keys in
/// `input`, and of the function keys bevy and the desktop already spend.
///
/// Public because `ui::help` lists it, and it lists it from here rather than
/// from a copy: a key written down twice is a key one of the two gets wrong.
pub const KEY: KeyCode = KeyCode::F10;

pub struct SignInPlugin;

impl Plugin for SignInPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(
            SupaAuthPlugin::new(url(), anon_key())
                // The session outlives the access token, and a player who has
                // been in the world for an hour should not be asked again.
                .with_auto_refresh(),
        )
        .add_plugins(super::naming::NamingPlugin)
        .add_message::<SignIn>()
        .init_resource::<Waiting>()
        .add_systems(Update, (pressed, asked, caught, landed).chain());
    }
}

fn url() -> String {
    std::env::var("RAREICON_SUPABASE_URL").unwrap_or_else(|_| SUPABASE_URL.to_string())
}

fn anon_key() -> String {
    std::env::var("RAREICON_SUPABASE_ANON_KEY").unwrap_or_else(|_| SUPABASE_ANON_KEY.to_string())
}

/// The callback the loopback listener is waiting for, if a sign-in is running.
///
/// One at a time: a second press while a browser tab is already open would
/// bind a second port and orphan the first, and the player only has one
/// browser to answer in.
#[derive(Resource, Default)]
struct Waiting(Option<Receiver<String>>);

/// Ask to sign in. Read by [`asked`], so any part of the game can start one
/// without knowing what a loopback socket is.
#[derive(Message)]
pub struct SignIn {
    /// A GoTrue provider name: `discord`, `github`, `twitch`.
    pub provider: String,
}

impl Default for SignIn {
    fn default() -> Self {
        Self {
            provider: std::env::var("RAREICON_SIGNIN_PROVIDER")
                .unwrap_or_else(|_| DEFAULT_PROVIDER.to_string()),
        }
    }
}

/// The one way into this from the keyboard. A message rather than a call, so
/// a menu button can start the same sign-in later without knowing anything
/// about it.
fn pressed(keys: Res<ButtonInput<KeyCode>>, mut asks: MessageWriter<SignIn>) {
    if keys.just_pressed(KEY) {
        asks.write(SignIn::default());
    }
}

fn asked(
    mut asks: MessageReader<SignIn>,
    auth: Res<SupabaseAuth>,
    mut waiting: ResMut<Waiting>,
    i18n: Res<I18n>,
) {
    let Some(ask) = asks.read().last() else {
        return;
    };

    if waiting.0.is_some() {
        info!("a sign-in is already waiting on the browser");
        return;
    }

    let listener = match TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))) {
        Ok(listener) => listener,
        Err(error) => {
            warn!("could not open a door for the browser to answer on: {error}");
            return;
        }
    };

    let port = match listener.local_addr() {
        Ok(addr) => addr.port(),
        Err(error) => {
            warn!("the sign-in door has no address: {error}");
            return;
        }
    };

    let redirect = format!("http://127.0.0.1:{port}/callback");
    let authorize = auth.authorize_url(&ask.provider, &redirect);

    let pages = Pages::from(&*i18n);
    let (tx, rx) = bounded(1);
    std::thread::spawn(move || {
        if let Some(answer) = wait_for_callback(&listener, &pages) {
            let _ = tx.send(answer);
        }
    });
    waiting.0 = Some(rx);

    if let Err(error) = crate::link::open(&authorize) {
        // Not fatal: the URL is printed, and a player can paste it. A browser
        // that will not open is a desktop configuration, not a sign-in error.
        warn!("could not open a browser ({error}); sign in here: {authorize}");
    } else {
        info!("signing in as a {} user, in your browser", ask.provider);
    }
}

/// Hands a caught callback URL to the auth client. Separate from [`asked`] so
/// the wait is a poll of a channel rather than a thread holding the world.
fn caught(mut waiting: ResMut<Waiting>, auth: Res<SupabaseAuth>) {
    let Some(rx) = waiting.0.as_ref() else {
        return;
    };

    match rx.try_recv() {
        Ok(url) => {
            waiting.0 = None;
            auth.complete_oauth(&url);
        }
        Err(TryRecvError::Empty) => {}
        // The thread ended without an answer: a timeout, or a browser that
        // never came back. Another press may try again.
        Err(TryRecvError::Disconnected) => {
            waiting.0 = None;
            warn!("the browser never answered the sign-in");
        }
    }
}

/// Puts a session where the door will find it, and asks to be re-admitted.
///
/// Re-knocking is the whole point: a player who signs in mid-session is
/// holding a connect token minted for a guest, and the only way to arrive as
/// somebody is to ask the door again.
fn landed(
    mut events: MessageReader<AuthEvent>,
    mut credential: ResMut<Credential>,
    mut status: ResMut<Status>,
) {
    for event in events.read() {
        match event {
            AuthEvent::SignedIn(session) => {
                credential.0 = Some(session.access_token.clone());
                // Only knock once this token says who the player is. A token
                // with no `kbve_username` would arrive as an account the door
                // has to invent a name for, and `naming` is about to claim one
                // and refresh -- which would swap the body out from under a
                // player who has just landed. `naming` asks when it settles,
                // whether or not it got the name.
                if !super::naming::claim_of(&session.access_token).is_empty() {
                    info!(
                        "signed in as {}",
                        session.user.email.as_deref().unwrap_or("a player")
                    );
                    *status = Status::Asking;
                }
            }
            // A refresh replaces the token the next knock should carry, and
            // nothing else: the player is already in the world.
            AuthEvent::Refreshed(session) => {
                credential.0 = Some(session.access_token.clone());
            }
            AuthEvent::SignedOut => {
                credential.0 = None;
                *status = Status::Asking;
            }
            AuthEvent::Failed(why) => warn!("the sign-in failed: {why}"),
        }
    }
}

/// Serves two requests and stops: the redirect GoTrue sends the browser to,
/// and the one that page makes to hand the fragment over.
fn wait_for_callback(listener: &TcpListener, pages: &Pages) -> Option<String> {
    listener
        .set_nonblocking(false)
        .expect("a blocking loopback listener");

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(WAIT_SECS);

    while std::time::Instant::now() < deadline {
        let Ok((stream, _)) = listener.accept() else {
            continue;
        };

        match serve(stream, pages) {
            Served::Relayed => continue,
            Served::Answered(url) => return Some(url),
            Served::Ignored => continue,
        }
    }

    None
}

/// The words on the two pages, taken out of the catalog before the thread
/// that serves them leaves the world behind.
struct Pages {
    signed_in: String,
    finishing: String,
}

impl From<&I18n> for Pages {
    fn from(i18n: &I18n) -> Self {
        use crate::i18n::keys::net::signin;
        Self {
            signed_in: i18n.get(signin::SIGNED_IN).to_string(),
            finishing: i18n.get(signin::FINISHING).to_string(),
        }
    }
}

const PAGE_HEAD: &str = "<!doctype html><meta charset=utf-8><title>RareIcon</title>\
     <body style=\"font:16px system-ui;padding:3rem\">";

enum Served {
    /// The page that reads its own fragment went out.
    Relayed,
    /// The tokens came back.
    Answered(String),
    Ignored,
}

fn serve(mut stream: TcpStream, pages: &Pages) -> Served {
    let mut line = String::new();
    if BufReader::new(&stream).read_line(&mut line).is_err() {
        return Served::Ignored;
    }

    // `GET /callback?... HTTP/1.1`
    let target = line.split_whitespace().nth(1).unwrap_or("/");

    if target.starts_with("/token") {
        let answer = format!("http://127.0.0.1/{target}");
        let _ = reply(
            &mut stream,
            "text/html",
            &format!("{PAGE_HEAD}{}", pages.signed_in),
        );
        return Served::Answered(answer);
    }

    // Everything else is the redirect GoTrue sent the browser to. The tokens
    // are in the fragment, which never reaches this socket, so the page asks
    // for itself again with the fragment moved into the query string. The
    // `search` branch is for a project configured to answer with a code.
    let _ = reply(
        &mut stream,
        "text/html",
        &format!(
            "{PAGE_HEAD}{}\
             <script>\
             var carried = location.hash.slice(1) || location.search.slice(1);\
             location.replace('/token?' + carried);\
             </script>",
            pages.finishing
        ),
    );
    Served::Relayed
}

fn reply(stream: &mut TcpStream, kind: &str, body: &str) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: {kind}; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_default_sign_in_names_a_provider() {
        assert!(!SignIn::default().provider.is_empty());
    }

    /// The fragment is the only place the tokens are, and a server cannot see
    /// one. What arrives is the second request, and it has to carry them.
    #[test]
    fn the_token_request_is_what_is_answered() {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).unwrap();
        let port = listener.local_addr().unwrap().port();

        let pages = Pages::from(&crate::i18n::english());
        let caught = std::thread::spawn(move || wait_for_callback(&listener, &pages));

        let mut first = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(first, "GET /callback HTTP/1.1\r\n\r\n").unwrap();
        drop(first);

        let mut second = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(
            second,
            "GET /token?access_token=abc&refresh_token=d HTTP/1.1\r\n\r\n"
        )
        .unwrap();
        drop(second);

        let answer = caught.join().unwrap().expect("the tokens came back");
        assert!(answer.contains("access_token=abc"));
    }
}
