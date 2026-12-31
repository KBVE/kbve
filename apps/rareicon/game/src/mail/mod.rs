//! Letters. A signed-in player online reads their own herbmail, through
//! `services/mail` with their own session; everybody else gets a [`Stub`]
//! that answers the same questions for this session only. The window asks
//! with an [`Ask`] and hears a [`Heard`], and never knows which it got.

pub mod seen;
mod stub;
pub mod wire;

use std::sync::{Arc, Mutex, PoisonError};

use bevy::prelude::*;
use kbve_i18n::I18n;

use crate::GameSet;
use crate::i18n::keys::mail::refusal;
pub use stub::Stub;

pub const DOMAIN: &str = "herbmail.com";

#[derive(Clone, Debug, PartialEq)]
pub struct Account {
    pub address: Option<String>,
    pub sent_today: u32,
    pub daily_cap: u32,
    /// Letters that go nowhere and are gone when the game closes.
    pub session_only: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Thread {
    pub id: String,
    pub subject: String,
    pub with: Vec<String>,
    pub count: u32,
    pub snippet: String,
    pub at: String,
    pub failed: bool,
    /// The last letter in it came in rather than went out.
    pub last_in: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Letter {
    pub id: String,
    pub incoming: bool,
    pub from: String,
    pub to: String,
    pub subject: String,
    pub text: String,
    pub message_id: Option<String>,
    pub at: String,
    pub failed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Conversation {
    pub id: String,
    pub subject: String,
    pub letters: Vec<Letter>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Draft {
    pub to: String,
    pub subject: String,
    pub body: String,
    pub in_reply_to: Option<String>,
}

/// Where another player stands with this one. A block is not among them:
/// herbmail ends the friendship and lists nothing for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Friends,
    AskedYou,
    YouAsked,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Friend {
    pub name: String,
    pub standing: Standing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Ask,
    Accept,
    Decline,
    Remove,
    Block,
    Unblock,
}

/// One thing done about another player, by their username.
#[derive(Clone, Debug, PartialEq)]
pub struct Deal {
    pub name: String,
    pub act: Act,
}

#[derive(Message, Clone, Debug, PartialEq)]
pub enum Ask {
    Account,
    Threads,
    Thread(String),
    Send(Draft),
    Friends,
    Deal(Deal),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    SignedOut,
    Unreachable,
    Said { status: u16, reason: String },
}

impl Refusal {
    pub fn said(status: u16, reason: impl Into<String>) -> Self {
        Refusal::Said {
            status,
            reason: reason.into(),
        }
    }

    pub fn words(&self, i18n: &I18n) -> String {
        let (status, reason) = match self {
            Refusal::SignedOut => return i18n.get(refusal::SIGNED_OUT).into(),
            Refusal::Unreachable => return i18n.get(refusal::UNREACHABLE).into(),
            Refusal::Said { status, reason } => (*status, reason.as_str()),
        };
        let key = match reason {
            "not_a_reply" => refusal::NOT_A_REPLY,
            "daily_cap" => refusal::DAILY_CAP,
            "rate_limited" => refusal::RATE_LIMITED,
            "no_username" => refusal::NO_USERNAME,
            "self" => refusal::SELF,
            "no_such_user" | "missing_user" => refusal::NO_SUCH_USER,
            "bad_username" => refusal::BAD_USERNAME,
            "no_pending_request" => refusal::NO_PENDING_REQUEST,
            "not_yours_to_answer" => refusal::NOT_YOURS_TO_ANSWER,
            "too_many_pending" => refusal::TOO_MANY_PENDING,
            "bad_recipient" => refusal::BAD_RECIPIENT,
            "empty_body" | "bad_body" => refusal::EMPTY_BODY,
            "too_large" | "message too large" => refusal::TOO_LARGE,
            "relay failed" => refusal::RELAY_FAILED,
            "not found" => refusal::NOT_FOUND,
            _ if status == 401 => refusal::SESSION_ENDED,
            other => return i18n.fmt(refusal::OTHER, &[("reason", &other)]),
        };
        i18n.get(key).into()
    }
}

#[derive(Message, Clone, Debug, PartialEq)]
pub enum Heard {
    Account(Result<Account, Refusal>),
    Threads(Result<Vec<Thread>, Refusal>),
    Thread(Result<Conversation, Refusal>),
    Sent(Result<(), Refusal>),
    Friends(Result<Vec<Friend>, Refusal>),
    Dealt(Deal, Result<(), Refusal>),
    /// The mailbox behind the window changed; what it showed is another's.
    Switched,
}

/// One of two: [`Stub`], or herbmail itself (`net::mail`). Answers go through
/// `back` whenever they are ready, and a slow one never holds a frame.
pub trait Mailbox: Send + Sync + 'static {
    fn ask(&mut self, ask: Ask, back: Back);

    /// The username whose herbmail this is; `None` for one that keeps nothing.
    fn owner(&self) -> Option<&str> {
        None
    }
}

type Pile = Arc<Mutex<Vec<(u64, Heard)>>>;

/// Stamped with the mailbox it was handed to, so an answer still in flight
/// from the last one is dropped rather than shown as this one's.
#[derive(Clone)]
pub struct Back {
    pile: Pile,
    mailbox: u64,
}

impl Back {
    pub fn answer(&self, heard: Heard) {
        self.pile
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((self.mailbox, heard));
    }
}

#[derive(Resource)]
pub struct Post {
    mailbox: Box<dyn Mailbox>,
    which: u64,
    pile: Pile,
}

impl Default for Post {
    fn default() -> Self {
        Self {
            mailbox: Box::new(Stub::default()),
            which: 0,
            pile: Pile::default(),
        }
    }
}

impl Post {
    /// The only switch between the two mailboxes.
    pub fn switch(&mut self, mailbox: Box<dyn Mailbox>) {
        self.mailbox = mailbox;
        self.which += 1;
        self.back().answer(Heard::Switched);
    }

    /// Whose herbmail is behind the window, when it is herbmail at all.
    pub fn owner(&self) -> Option<&str> {
        self.mailbox.owner()
    }

    fn back(&self) -> Back {
        Back {
            pile: self.pile.clone(),
            mailbox: self.which,
        }
    }

    fn ask(&mut self, ask: Ask) {
        let back = self.back();
        self.mailbox.ask(ask, back);
    }

    fn drain(&self) -> Vec<Heard> {
        let mut pile = self.pile.lock().unwrap_or_else(PoisonError::into_inner);
        if pile.is_empty() {
            return Vec::new();
        }
        let which = self.which;
        pile.drain(..)
            .filter(|(mailbox, _)| *mailbox == which)
            .map(|(_, heard)| heard)
            .collect()
    }
}

/// `net::mail` orders its switch before this.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Deliver;

pub struct MailPlugin;

impl Plugin for MailPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Post>()
            .init_resource::<seen::Seen>()
            .add_message::<Ask>()
            .add_message::<Heard>()
            .add_message::<seen::LetterWaits>()
            .add_systems(
                Update,
                (seen::poll, deliver, collect, seen::heed)
                    .chain()
                    .in_set(Deliver)
                    .in_set(GameSet::Simulate),
            );
    }
}

fn deliver(mut asks: MessageReader<Ask>, mut post: ResMut<Post>) {
    for ask in asks.read() {
        post.ask(ask.clone());
    }
}

fn collect(post: Res<Post>, mut heard: MessageWriter<Heard>) {
    heard.write_batch(post.drain());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_backends_reasons_read_as_plain_words() {
        let i18n = crate::i18n::english();
        let words = |reason: &str| Refusal::said(403, reason).words(&i18n);
        assert_eq!(words("not_a_reply"), i18n.get(refusal::NOT_A_REPLY));
        assert_eq!(words("missing_user"), i18n.get(refusal::NO_SUCH_USER));
        assert_eq!(words("relay failed"), i18n.get(refusal::RELAY_FAILED));
        assert_eq!(words("message too large"), i18n.get(refusal::TOO_LARGE));
        assert_eq!(
            Refusal::said(401, "token expired").words(&i18n),
            i18n.get(refusal::SESSION_ENDED)
        );
        assert_eq!(words("something_new"), "The post said no (something_new).");
        assert!(words("daily_cap").contains("today"));
        assert!(words("no_such_user").contains("Nobody"));
    }

    struct Slow(Vec<Back>);

    impl Mailbox for Slow {
        fn ask(&mut self, _ask: Ask, back: Back) {
            self.0.push(back);
        }
    }

    #[test]
    fn an_answer_from_the_last_mailbox_is_not_shown_as_this_ones() {
        let mut post = Post::default();
        post.switch(Box::new(Slow(Vec::new())));
        post.ask(Ask::Threads);
        let late = post.back();
        assert_eq!(post.drain(), vec![Heard::Switched]);

        post.switch(Box::new(Stub::default()));
        late.answer(Heard::Threads(Ok(Vec::new())));
        assert_eq!(
            post.drain(),
            vec![Heard::Switched],
            "a stale answer got through"
        );
    }

    #[test]
    fn the_window_hears_the_stub_through_messages() {
        let mut app = App::new();
        app.add_plugins(MailPlugin).init_resource::<Time<Real>>();
        app.world_mut().write_message(Ask::Account);
        app.update();
        let heard: Vec<Heard> = app
            .world_mut()
            .resource_mut::<Messages<Heard>>()
            .drain()
            .collect();
        assert!(
            matches!(&heard[..], [Heard::Account(Ok(account))] if account.session_only),
            "{heard:?}"
        );
    }
}
