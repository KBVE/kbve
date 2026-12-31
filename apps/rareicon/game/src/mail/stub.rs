//! The mailbox of a guest, of the offline game, and of anyone without a
//! session: herbmail's answers, kept in memory. A letter to oneself comes
//! back; a letter to anyone else is kept in the thread and goes nowhere. Every
//! name is somebody, and asks to be friends are accepted at once, since there
//! is nobody on the other end to answer one.

use super::wire::{MAX_BODY, snippet};
use super::{
    Account, Act, Ask, Back, Conversation, DOMAIN, Deal, Draft, Friend, Heard, Letter, Mailbox,
    Refusal, Standing,
};

const POSTMASTER: &str = "postmaster@herbmail.com";

const NAME: &str = "guest";

/// `services/mail`'s own limit on a username.
const MAX_NAME: usize = 64;

const WELCOME: &str = "Welcome to the post.\n\nLetters written here last as long as this \
session does. Sign in and play online, and this window is your own herbmail: \
your username at herbmail.com, which anyone can write to.\n\nAnswer this one to see a reply \
land in its thread.";

struct Kept {
    thread: String,
    letter: Letter,
}

pub struct Stub {
    address: String,
    kept: Vec<Kept>,
    made: u32,
    friends: Vec<Friend>,
    blocked: Vec<String>,
}

impl Default for Stub {
    fn default() -> Self {
        let mut stub = Self {
            address: format!("{NAME}@{DOMAIN}"),
            kept: Vec::new(),
            made: 0,
            friends: Vec::new(),
            blocked: Vec::new(),
        };
        let thread = stub.fresh("thread");
        let letter = Letter {
            id: stub.fresh("letter"),
            incoming: true,
            from: POSTMASTER.into(),
            to: stub.address.clone(),
            subject: "Your letters".into(),
            text: WELCOME.into(),
            message_id: Some(stub.message_id()),
            at: String::new(),
            failed: false,
        };
        stub.kept.push(Kept { thread, letter });
        stub
    }
}

impl Mailbox for Stub {
    fn ask(&mut self, ask: Ask, back: Back) {
        back.answer(self.answer(ask));
    }
}

impl Stub {
    fn fresh(&mut self, what: &str) -> String {
        self.made += 1;
        format!("{what}-{}", self.made)
    }

    fn message_id(&mut self) -> String {
        format!("<{}@{DOMAIN}>", self.fresh("stub"))
    }

    pub fn answer(&mut self, ask: Ask) -> Heard {
        match ask {
            Ask::Account => Heard::Account(Ok(Account {
                address: Some(self.address.clone()),
                sent_today: self
                    .kept
                    .iter()
                    .filter(|kept| !kept.letter.incoming)
                    .count() as u32,
                daily_cap: 0,
                session_only: true,
            })),
            Ask::Threads => Heard::Threads(Ok(self.threads())),
            Ask::Thread(id) => Heard::Thread(
                self.conversation(&id)
                    .ok_or_else(|| Refusal::said(404, "not found")),
            ),
            Ask::Send(draft) => Heard::Sent(self.send(draft)),
            Ask::Friends => Heard::Friends(Ok(self.friends.clone())),
            Ask::Deal(deal) => {
                let done = self.deal(&deal);
                Heard::Dealt(deal, done)
            }
        }
    }

    /// Herbmail's rules for a friendship, with the other side always saying yes.
    fn deal(&mut self, deal: &Deal) -> Result<(), Refusal> {
        let name = deal.name.trim().to_ascii_lowercase();
        if name.is_empty() || name.len() > MAX_NAME {
            return Err(Refusal::said(422, "bad_username"));
        }
        if name == NAME {
            return Err(Refusal::said(403, "self"));
        }
        let at = self.friends.iter().position(|friend| friend.name == name);
        match deal.act {
            // A block answers an ask the way an ignored one is answered.
            Act::Ask if self.blocked.contains(&name) => {}
            Act::Ask => match at {
                Some(at) => self.friends[at].standing = Standing::Friends,
                None => self.friends.insert(
                    0,
                    Friend {
                        name,
                        standing: Standing::Friends,
                    },
                ),
            },
            Act::Accept | Act::Decline => {
                let Some(at) = at.filter(|at| self.friends[*at].standing == Standing::AskedYou)
                else {
                    return Err(Refusal::said(409, "no_pending_request"));
                };
                match deal.act {
                    Act::Accept => self.friends[at].standing = Standing::Friends,
                    _ => {
                        self.friends.remove(at);
                    }
                }
            }
            Act::Remove => {
                self.friends.retain(|friend| friend.name != name);
            }
            Act::Block => {
                self.friends.retain(|friend| friend.name != name);
                if !self.blocked.contains(&name) {
                    self.blocked.push(name);
                }
            }
            Act::Unblock => self.blocked.retain(|blocked| *blocked != name),
        }
        Ok(())
    }

    /// Newest first, as herbmail lists them.
    fn threads(&self) -> Vec<super::Thread> {
        let mut order: Vec<&str> = Vec::new();
        for kept in self.kept.iter().rev() {
            if !order.contains(&kept.thread.as_str()) {
                order.push(&kept.thread);
            }
        }
        order
            .into_iter()
            .filter_map(|id| {
                let conversation = self.conversation(id)?;
                let last = conversation.letters.last()?;
                let mut with: Vec<String> = Vec::new();
                for letter in &conversation.letters {
                    for address in [&letter.from, &letter.to] {
                        if *address != self.address && !with.contains(address) {
                            with.push(address.clone());
                        }
                    }
                }
                if with.is_empty() {
                    with.push(self.address.clone());
                }
                Some(super::Thread {
                    id: conversation.id.clone(),
                    subject: conversation.subject.clone(),
                    with,
                    count: conversation.letters.len() as u32,
                    snippet: snippet(&last.text),
                    at: last.at.clone(),
                    failed: false,
                    last_in: last.incoming,
                })
            })
            .collect()
    }

    fn conversation(&self, id: &str) -> Option<Conversation> {
        let letters: Vec<Letter> = self
            .kept
            .iter()
            .filter(|kept| kept.thread == id)
            .map(|kept| kept.letter.clone())
            .collect();
        Some(Conversation {
            id: id.to_string(),
            subject: letters.first()?.subject.clone(),
            letters,
        })
    }

    /// Herbmail's own checks on a letter's shape. Its policy -- who may be
    /// written to, and how many a day -- has nobody to apply to here.
    fn send(&mut self, draft: Draft) -> Result<(), Refusal> {
        let to = draft.to.trim().to_ascii_lowercase();
        if to.is_empty() || to.chars().any(char::is_whitespace) || to.matches('@').count() != 1 {
            return Err(Refusal::said(422, "bad_recipient"));
        }
        if draft.body.trim().is_empty() {
            return Err(Refusal::said(422, "empty_body"));
        }
        if draft.body.len() > MAX_BODY {
            return Err(Refusal::said(422, "message too large"));
        }
        let thread = draft
            .in_reply_to
            .as_deref()
            .and_then(|parent| {
                self.kept
                    .iter()
                    .find(|kept| kept.letter.message_id.as_deref() == Some(parent))
            })
            .map(|kept| kept.thread.clone())
            .unwrap_or_else(|| self.fresh("thread"));
        let subject = draft.subject.trim().to_string();
        let sent = Letter {
            id: self.fresh("letter"),
            incoming: false,
            from: self.address.clone(),
            to: to.clone(),
            subject: subject.clone(),
            text: draft.body.clone(),
            message_id: Some(self.message_id()),
            at: String::new(),
            failed: false,
        };
        self.kept.push(Kept {
            thread: thread.clone(),
            letter: sent,
        });
        if to == self.address {
            let back = Letter {
                id: self.fresh("letter"),
                incoming: true,
                from: self.address.clone(),
                to,
                subject,
                text: draft.body,
                message_id: Some(self.message_id()),
                at: String::new(),
                failed: false,
            };
            self.kept.push(Kept {
                thread,
                letter: back,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn threads(stub: &mut Stub) -> Vec<super::super::Thread> {
        match stub.answer(Ask::Threads) {
            Heard::Threads(Ok(threads)) => threads,
            other => panic!("{other:?}"),
        }
    }

    fn read(stub: &mut Stub, id: &str) -> Conversation {
        match stub.answer(Ask::Thread(id.into())) {
            Heard::Thread(Ok(conversation)) => conversation,
            other => panic!("{other:?}"),
        }
    }

    fn draft(to: &str, body: &str, in_reply_to: Option<String>) -> Draft {
        Draft {
            to: to.into(),
            subject: "hello".into(),
            body: body.into(),
            in_reply_to,
        }
    }

    #[test]
    fn a_new_mailbox_holds_one_welcome_letter() {
        let mut stub = Stub::default();
        let listed = threads(&mut stub);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].with, vec![POSTMASTER.to_string()]);
        let letter = &read(&mut stub, &listed[0].id).letters[0];
        assert!(letter.incoming);
        assert!(letter.text.contains("Sign in"));
    }

    #[test]
    fn its_account_says_it_is_for_this_session_only() {
        let Heard::Account(Ok(account)) = Stub::default().answer(Ask::Account) else {
            panic!("no account");
        };
        assert!(account.session_only);
        assert!(account.address.unwrap().ends_with("@herbmail.com"));
    }

    #[test]
    fn a_reply_lands_in_the_thread_it_answers() {
        let mut stub = Stub::default();
        let welcome = threads(&mut stub).remove(0);
        let parent = read(&mut stub, &welcome.id).letters[0].message_id.clone();

        assert_eq!(
            stub.answer(Ask::Send(draft(POSTMASTER, "thank you", parent))),
            Heard::Sent(Ok(()))
        );
        let listed = threads(&mut stub);
        assert_eq!(listed.len(), 1, "the reply started a thread of its own");
        let conversation = read(&mut stub, &welcome.id);
        assert_eq!(conversation.letters.len(), 2);
        assert!(!conversation.letters[1].incoming);
        assert_eq!(conversation.letters[1].to, POSTMASTER);
    }

    #[test]
    fn a_letter_to_oneself_comes_back() {
        let mut stub = Stub::default();
        let me = "guest@herbmail.com";
        assert_eq!(
            stub.answer(Ask::Send(draft(me, "a note", None))),
            Heard::Sent(Ok(()))
        );
        let newest = threads(&mut stub).remove(0);
        assert_eq!(newest.count, 2);
        assert_eq!(newest.snippet, "a note");
        let letters = read(&mut stub, &newest.id).letters;
        assert!(!letters[0].incoming && letters[1].incoming);
    }

    #[test]
    fn a_letter_to_anyone_else_is_kept_and_goes_nowhere() {
        let mut stub = Stub::default();
        stub.answer(Ask::Send(draft("friend@example.com", "hi", None)));
        let listed = threads(&mut stub);
        assert_eq!(listed.len(), 2, "newest first, beside the welcome");
        assert_eq!(listed[0].with, vec!["friend@example.com".to_string()]);
        assert_eq!(listed[0].count, 1);
    }

    #[test]
    fn a_misshapen_letter_is_refused_as_herbmail_refuses_it() {
        let mut stub = Stub::default();
        let refused = |stub: &mut Stub, draft: Draft| match stub.answer(Ask::Send(draft)) {
            Heard::Sent(Err(Refusal::Said { reason, .. })) => reason,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            refused(&mut stub, draft("nobody", "hi", None)),
            "bad_recipient"
        );
        assert_eq!(
            refused(&mut stub, draft("a b@c.d", "hi", None)),
            "bad_recipient"
        );
        assert_eq!(
            refused(&mut stub, draft("a@b.c", "   ", None)),
            "empty_body"
        );
        let long = "x".repeat(MAX_BODY + 1);
        assert_eq!(
            refused(&mut stub, draft("a@b.c", &long, None)),
            "message too large"
        );
        assert_eq!(threads(&mut stub).len(), 1, "a refused letter was kept");
    }

    #[test]
    fn an_unknown_thread_is_not_found() {
        assert_eq!(
            Stub::default().answer(Ask::Thread("nope".into())),
            Heard::Thread(Err(Refusal::said(404, "not found")))
        );
    }

    fn deal(stub: &mut Stub, name: &str, act: Act) -> Result<(), Refusal> {
        match stub.answer(Ask::Deal(Deal {
            name: name.into(),
            act,
        })) {
            Heard::Dealt(_, done) => done,
            other => panic!("{other:?}"),
        }
    }

    fn friends(stub: &mut Stub) -> Vec<(String, Standing)> {
        match stub.answer(Ask::Friends) {
            Heard::Friends(Ok(friends)) => friends
                .into_iter()
                .map(|friend| (friend.name, friend.standing))
                .collect(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_ask_to_be_friends_is_accepted_at_once() {
        let mut stub = Stub::default();
        assert!(friends(&mut stub).is_empty());
        assert_eq!(deal(&mut stub, " Ann ", Act::Ask), Ok(()));
        assert_eq!(deal(&mut stub, "bob", Act::Ask), Ok(()));
        assert_eq!(
            friends(&mut stub),
            vec![
                ("bob".to_string(), Standing::Friends),
                ("ann".to_string(), Standing::Friends),
            ],
            "newest first, as herbmail lists them"
        );
        assert_eq!(deal(&mut stub, "ann", Act::Ask), Ok(()));
        assert_eq!(friends(&mut stub).len(), 2, "asked twice, listed twice");
        assert_eq!(deal(&mut stub, "ann", Act::Remove), Ok(()));
        assert_eq!(
            friends(&mut stub),
            vec![("bob".to_string(), Standing::Friends)]
        );
    }

    #[test]
    fn a_block_ends_a_friendship_and_ignores_the_next_ask() {
        let mut stub = Stub::default();
        deal(&mut stub, "ann", Act::Ask).unwrap();
        assert_eq!(deal(&mut stub, "ann", Act::Block), Ok(()));
        assert!(friends(&mut stub).is_empty());
        assert_eq!(deal(&mut stub, "ann", Act::Ask), Ok(()));
        assert!(
            friends(&mut stub).is_empty(),
            "a blocked name was befriended"
        );
        deal(&mut stub, "ann", Act::Unblock).unwrap();
        deal(&mut stub, "ann", Act::Ask).unwrap();
        assert_eq!(friends(&mut stub).len(), 1);
    }

    #[test]
    fn a_deal_is_refused_as_herbmail_refuses_it() {
        let mut stub = Stub::default();
        assert_eq!(
            deal(&mut stub, "guest", Act::Ask),
            Err(Refusal::said(403, "self"))
        );
        assert_eq!(
            deal(&mut stub, "  ", Act::Ask),
            Err(Refusal::said(422, "bad_username"))
        );
        assert_eq!(
            deal(&mut stub, "ann", Act::Accept),
            Err(Refusal::said(409, "no_pending_request"))
        );
        deal(&mut stub, "ann", Act::Ask).unwrap();
        assert_eq!(
            deal(&mut stub, "ann", Act::Decline),
            Err(Refusal::said(409, "no_pending_request")),
            "an accepted friendship was answered again"
        );
    }
}
