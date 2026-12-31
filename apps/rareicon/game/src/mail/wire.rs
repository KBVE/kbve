//! `services/mail`'s routes and answers, in the game's words. Pure, so both
//! transports in `net::mail` share it and the tests need no network.

use kbve_proto::kbve::mail::v1 as mail;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::{
    Account, Act, Ask, Conversation, DOMAIN, Friend, Heard, Letter, Refusal, Standing, Thread,
};

/// `services/mail`'s own limit on a body.
pub const MAX_BODY: usize = 64 * 1024;

const SNIPPET: usize = 200;

/// A route under `/mail`.
#[derive(Debug, PartialEq)]
pub struct Call {
    pub method: &'static str,
    pub path: String,
    pub body: Option<String>,
}

fn post(path: &str, body: &impl serde::Serialize) -> Call {
    Call {
        method: "POST",
        path: path.into(),
        body: serde_json::to_string(body).ok(),
    }
}

pub fn call(ask: &Ask) -> Call {
    let get = |path: String| Call {
        method: "GET",
        path,
        body: None,
    };
    match ask {
        Ask::Account => get("/me".into()),
        Ask::Threads => get("/threads?limit=50".into()),
        Ask::Thread(id) => get(format!("/threads/{id}")),
        Ask::Send(draft) => post(
            "/send",
            &mail::SendRequest {
                to: draft.to.trim().into(),
                subject: draft.subject.trim().into(),
                body: draft.body.clone(),
                in_reply_to: draft.in_reply_to.clone(),
            },
        ),
        Ask::Friends => get("/friends?limit=100".into()),
        Ask::Deal(deal) => {
            let (action, accept) = match deal.act {
                Act::Ask => ("request", None),
                Act::Accept => ("respond", Some(true)),
                Act::Decline => ("respond", Some(false)),
                Act::Remove => ("remove", None),
                Act::Block => ("block", None),
                Act::Unblock => ("unblock", None),
            };
            post(
                "/friends",
                &mail::FriendActRequest {
                    username: deal.name.trim().into(),
                    action: action.into(),
                    accept,
                },
            )
        }
    }
}

/// `answer` is the status and body text, or `None` when nobody is signed in to
/// ask as. Status 0 is a request that never arrived.
pub fn heard(ask: &Ask, answer: Option<(u16, &str)>) -> Heard {
    let read = || -> Result<Value, Refusal> {
        let (status, body) = answer.ok_or(Refusal::SignedOut)?;
        if status == 0 {
            return Err(Refusal::Unreachable);
        }
        let value: Value = serde_json::from_str(body).unwrap_or(Value::Null);
        if !(200..300).contains(&status) {
            let reason = serde_json::from_value::<mail::Failure>(value)
                .map(|failure| failure.error)
                .unwrap_or_else(|_| format!("http_{status}"));
            return Err(Refusal::Said { status, reason });
        }
        Ok(value)
    };
    fn parsed<T: DeserializeOwned, U>(
        value: Value,
        into: impl FnOnce(T) -> U,
    ) -> Result<U, Refusal> {
        serde_json::from_value(value)
            .map(into)
            .map_err(|_| Refusal::said(502, "unreadable"))
    }
    match ask {
        Ask::Account => Heard::Account(read().and_then(|v| parsed(v, account))),
        Ask::Threads => Heard::Threads(read().and_then(|v| parsed(v, threads))),
        Ask::Thread(_) => Heard::Thread(read().and_then(|v| parsed(v, conversation))),
        Ask::Send(_) => Heard::Sent(read().map(|_| ())),
        Ask::Friends => Heard::Friends(read().and_then(|v| parsed(v, friends))),
        Ask::Deal(deal) => Heard::Dealt(deal.clone(), read().map(|_| ())),
    }
}

fn account(mailbox: mail::Mailbox) -> Account {
    let address = mailbox.address.or_else(|| {
        mailbox
            .username
            .filter(|name| !name.is_empty())
            .map(|name| format!("{name}@{DOMAIN}"))
    });
    Account {
        address,
        sent_today: mailbox.sent_24h.try_into().unwrap_or(u32::MAX),
        daily_cap: mailbox.daily_cap,
        session_only: false,
    }
}

fn threads(list: mail::ThreadList) -> Vec<Thread> {
    list.threads
        .into_iter()
        .map(|row| Thread {
            id: row.thread_id,
            subject: row.subject.unwrap_or_default(),
            with: row.participants,
            count: row.message_count.try_into().unwrap_or(u32::MAX),
            snippet: row.last_snippet.unwrap_or_default(),
            at: row.last_activity,
            failed: row.has_failure,
            last_in: row.last_direction == "in",
        })
        .collect()
}

/// A row whose username is gone has nobody left to write to or answer.
fn friends(list: mail::FriendList) -> Vec<Friend> {
    list.friends
        .into_iter()
        .filter_map(|row| {
            let standing = match row.state.as_str() {
                "accepted" => Standing::Friends,
                "pending" if row.incoming => Standing::AskedYou,
                "pending" => Standing::YouAsked,
                _ => return None,
            };
            Some(Friend {
                name: row.username.filter(|name| !name.is_empty())?,
                standing,
            })
        })
        .collect()
}

fn conversation(thread: mail::Thread) -> Conversation {
    let letters = thread
        .messages
        .into_iter()
        .map(|message| Letter {
            at: Some(message.received_at)
                .filter(|at| !at.is_empty())
                .or(message.sent_at)
                .unwrap_or_default(),
            id: message.id,
            incoming: message.direction == "in",
            from: message.from_addr,
            to: message.to_addr.unwrap_or_default(),
            subject: message.subject.unwrap_or_default(),
            text: message.body.and_then(|body| body.text).unwrap_or_default(),
            message_id: message.message_id,
            failed: message.error.is_some(),
        })
        .collect();
    Conversation {
        id: thread.thread_id,
        subject: thread.subject.unwrap_or_default(),
        letters,
    }
}

/// One line of a body, as the thread list previews it.
pub fn snippet(body: &str) -> String {
    body.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(SNIPPET)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::Draft;
    use super::*;

    #[test]
    fn a_letter_is_posted_as_the_route_reads_it() {
        let sent = call(&Ask::Send(Draft {
            to: " friend@herbmail.com ".into(),
            subject: "Re: hi".into(),
            body: "hello".into(),
            in_reply_to: Some("<a@b>".into()),
        }));
        assert_eq!((sent.method, sent.path.as_str()), ("POST", "/send"));
        let body: Value = serde_json::from_str(&sent.body.unwrap()).unwrap();
        assert_eq!(body["to"], "friend@herbmail.com");
        assert_eq!(body["in_reply_to"], "<a@b>");
        assert_eq!(call(&Ask::Thread("t".into())).path, "/threads/t");
    }

    #[test]
    fn the_mailbox_stats_give_an_address() {
        let answer = r#"{"user_id":"u","username":"h0lybyte","address":null,"inbound":1,"outbound":2,
            "sent_24h":3,"daily_cap":50,"retention_days":30}"#;
        let Heard::Account(Ok(account)) = heard(&Ask::Account, Some((200, answer))) else {
            panic!("no account");
        };
        assert_eq!(account.address.as_deref(), Some("h0lybyte@herbmail.com"));
        assert_eq!((account.sent_today, account.daily_cap), (3, 50));
        assert!(!account.session_only);
    }

    #[test]
    fn threads_and_their_letters_are_read() {
        let list = r#"{"threads":[{"thread_id":"t1","subject":"Hey","participants":["a@example.com"],
            "message_count":2,"last_activity":"2026-10-16T10:00:00Z","last_direction":"in",
            "last_status":"received","last_snippet":"how are you","has_failure":false}]}"#;
        let Heard::Threads(Ok(threads)) = heard(&Ask::Threads, Some((200, list))) else {
            panic!("no threads");
        };
        assert_eq!(threads[0].with, vec!["a@example.com".to_string()]);
        assert_eq!(threads[0].count, 2);
        assert!(threads[0].last_in);

        let one = r#"{"thread_id":"t1","subject":"Hey","messages":[
            {"id":"m1","status":"processed","via":"smtp","body_truncated":false,"direction":"in","from_addr":"a@example.com","to_addr":"me@herbmail.com",
             "subject":"Hey","message_id":"<x@example.com>","received_at":"2026-10-16T10:00:00Z",
             "error":null,"body":{"text":"how are you","html":null,"attachments":[]}},
            {"id":"m2","status":"failed","via":"smtp","body_truncated":false,"direction":"out","from_addr":"me@herbmail.com","to_addr":"a@example.com",
             "subject":"Re: Hey","message_id":null,"received_at":"2026-10-16T10:05:00Z",
             "error":"delivery failed","body":{"text":"fine","html":null,"attachments":[]}}]}"#;
        let Heard::Thread(Ok(conversation)) = heard(&Ask::Thread("t1".into()), Some((200, one)))
        else {
            panic!("no thread");
        };
        let [first, second] = &conversation.letters[..] else {
            panic!("two letters");
        };
        assert!(first.incoming && !first.failed);
        assert_eq!(first.message_id.as_deref(), Some("<x@example.com>"));
        assert!(!second.incoming && second.failed);
    }

    #[test]
    fn a_refusal_carries_the_services_reason() {
        let draft = Ask::Send(Draft::default());
        assert_eq!(
            heard(&draft, Some((403, r#"{"error":"not_a_reply"}"#))),
            Heard::Sent(Err(Refusal::said(403, "not_a_reply")))
        );
        assert_eq!(
            heard(&draft, Some((502, "<html>bad gateway</html>"))),
            Heard::Sent(Err(Refusal::said(502, "http_502")))
        );
        assert_eq!(heard(&draft, None), Heard::Sent(Err(Refusal::SignedOut)));
        assert_eq!(
            heard(&draft, Some((0, ""))),
            Heard::Sent(Err(Refusal::Unreachable))
        );
        assert_eq!(
            heard(&draft, Some((202, r#"{"id":"x"}"#))),
            Heard::Sent(Ok(()))
        );
    }

    #[test]
    fn friends_are_asked_for_and_dealt_with_as_the_route_reads_it() {
        assert_eq!(call(&Ask::Friends).path, "/friends?limit=100");
        let deal = |name: &str, act| {
            let sent = call(&Ask::Deal(super::super::Deal {
                name: name.into(),
                act,
            }));
            assert_eq!((sent.method, sent.path.as_str()), ("POST", "/friends"));
            serde_json::from_str::<Value>(&sent.body.unwrap()).unwrap()
        };
        let asked = deal(" h0lybyte ", Act::Ask);
        assert_eq!(asked["username"], "h0lybyte");
        assert_eq!(asked["action"], "request");
        assert!(asked["accept"].is_null());
        let declined = deal("a", Act::Decline);
        assert_eq!(declined["action"], "respond");
        assert_eq!(declined["accept"], false);
        assert_eq!(deal("a", Act::Accept)["accept"], true);
        assert_eq!(deal("a", Act::Unblock)["action"], "unblock");
    }

    #[test]
    fn the_friend_list_reads_who_asked_whom() {
        let list = r#"{"friends":[
            {"user_id":"1","username":"ann","state":"accepted","requested_by":"me","incoming":false,"created_at":"2026-10-16T10:00:00Z"},
            {"user_id":"2","username":"bob","state":"pending","requested_by":"2","incoming":true,"created_at":"2026-10-15T10:00:00Z"},
            {"user_id":"3","username":"cy","state":"pending","requested_by":"me","incoming":false,"created_at":"2026-10-14T10:00:00Z"},
            {"user_id":"4","username":null,"state":"accepted","requested_by":"me","incoming":false,"created_at":"2026-10-13T10:00:00Z"}]}"#;
        let Heard::Friends(Ok(friends)) = heard(&Ask::Friends, Some((200, list))) else {
            panic!("no friends");
        };
        let read: Vec<(&str, Standing)> = friends
            .iter()
            .map(|friend| (friend.name.as_str(), friend.standing))
            .collect();
        assert_eq!(
            read,
            vec![
                ("ann", Standing::Friends),
                ("bob", Standing::AskedYou),
                ("cy", Standing::YouAsked),
            ]
        );
        assert_eq!(
            heard(&Ask::Friends, Some((200, r#"{"friends":[]}"#))),
            Heard::Friends(Ok(Vec::new()))
        );
    }

    #[test]
    fn a_refused_deal_carries_the_reason_and_the_deal() {
        let deal = super::super::Deal {
            name: "nobody".into(),
            act: Act::Ask,
        };
        assert_eq!(
            heard(
                &Ask::Deal(deal.clone()),
                Some((404, r#"{"error":"no_such_user"}"#))
            ),
            Heard::Dealt(deal.clone(), Err(Refusal::said(404, "no_such_user")))
        );
        assert_eq!(
            heard(
                &Ask::Deal(deal.clone()),
                Some((200, r#"{"ok":true,"state":"pending"}"#))
            ),
            Heard::Dealt(deal, Ok(()))
        );
    }
}
