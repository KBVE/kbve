//! What a line becomes on the other network.

use bevy_chat::{ChatMessage, MessageKind};

/// Leads a far sender's name. In the name and not the platform, because the
/// clients know a closed set of platforms and show any other as unspecified.
const TAG: &str = "[LC] ";
/// Leaves room in IRC's 512 bytes for the prefix the server adds.
const MAX_BYTES: usize = 350;
const MAX_PARTS: usize = 4;

/// Plain text of a message: colours and control codes gone, `/me` spelled out.
/// `None` for any other CTCP and for a line with nothing left to say.
pub fn plain(raw: &str) -> Option<String> {
    let body = match raw.strip_prefix('\u{1}') {
        Some(ctcp) => {
            let action = ctcp.trim_end_matches('\u{1}').strip_prefix("ACTION ")?;
            format!("* {action}")
        }
        None => raw.to_owned(),
    };
    let mut out = String::with_capacity(body.len());
    let mut it = body.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\u{3}' => skip_colour(&mut it, 2, |c| c.is_ascii_digit()),
            '\u{4}' => skip_colour(&mut it, 6, |c| c.is_ascii_hexdigit()),
            '\t' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    let out = out.trim();
    (!out.is_empty()).then(|| out.to_owned())
}

fn skip_colour(
    it: &mut std::iter::Peekable<std::str::Chars<'_>>,
    width: usize,
    digit: fn(char) -> bool,
) {
    let run = |it: &mut std::iter::Peekable<std::str::Chars<'_>>| {
        (0..width)
            .take_while(|_| it.next_if(|&c| digit(c)).is_some())
            .count()
    };
    if run(it) == 0 {
        return;
    }
    let mut ahead = it.clone();
    if ahead.next() == Some(',') && ahead.next().is_some_and(digit) {
        it.next();
        run(it);
    }
}

/// Who a KBVE line is from and what it says, or `None` for one that is not
/// somebody talking. A bridge bot speaks for many, so the wrapped name counts.
pub fn said(channel: &str, nick: &str, raw: &str) -> Option<(String, String)> {
    let msg = ChatMessage::from_irc_or_plain(channel, nick, raw);
    if msg.kind != MessageKind::Chat || msg.sender.starts_with(TAG) {
        return None;
    }
    let sender: String = plain(&msg.sender)?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("_")
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | ',' | '*' | '?' | '!' | '@'))
        .take(32)
        .collect();
    (!sender.is_empty()).then_some((sender, plain(&msg.content)?))
}

/// Lines for the far network. The nick is split by a zero-width space so that
/// somebody there with the same one is not highlighted.
pub fn outbound(channel: &str, nick: &str, text: &str) -> Vec<String> {
    let mut chars = nick.chars();
    let first = chars.next().unwrap_or('?');
    split(text)
        .into_iter()
        .map(|part| {
            format!(
                "PRIVMSG {channel} :<{first}\u{200b}{}> {part}",
                chars.as_str()
            )
        })
        .collect()
}

/// Lines for the KBVE network, always a wrapped chat line, so text that spells
/// `[SYSTEM]` stays text.
pub fn inbound(channel: &str, nick: &str, text: &str) -> Vec<String> {
    split(text)
        .into_iter()
        .map(|mut part| {
            let wrapped = format!("[CHAT] {TAG}{nick}@irc: {part}");
            // A trailing JSON object would be read as the message's payload.
            if ChatMessage::from_irc_privmsg(channel, &wrapped).is_some_and(|m| m.payload.is_some())
            {
                part.push('\u{200b}');
            }
            ChatMessage::chat(&format!("{TAG}{nick}"), "irc", channel, &part).to_irc_privmsg()
        })
        .collect()
}

fn split(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        if parts.len() == MAX_PARTS {
            if let Some(last) = parts.last_mut() {
                *last = format!("{last} …");
            }
            break;
        }
        let mut end = rest.floor_char_boundary(MAX_BYTES);
        if end < rest.len()
            && let Some(space) = rest[..end].rfind(' ')
            && space > 0
        {
            end = space;
        }
        parts.push(rest[..end].to_owned());
        rest = rest[end..].trim_start();
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting_is_stripped_and_actions_are_spelled_out() {
        assert_eq!(plain("\u{2}hi\u{f} \u{3}04,12red\u{3}").unwrap(), "hi red");
        assert_eq!(plain("\u{3}4, then").unwrap(), ", then");
        assert_eq!(plain("\u{4}ff0000hex").unwrap(), "hex");
        assert_eq!(plain("\u{1}ACTION waves\u{1}").unwrap(), "* waves");
        assert_eq!(plain("\u{1}VERSION\u{1}"), None);
        assert_eq!(plain("\u{2}\u{2} "), None);
    }

    #[test]
    fn only_talk_leaves() {
        let from = |who: &str| Some((who.to_owned(), "hello".to_owned()));
        assert_eq!(said("#c", "bob", "hello"), from("bob"));
        assert_eq!(
            said("#c", "bridge", "[CHAT] Ann Lee@discord: hello"),
            from("Ann_Lee")
        );
        assert_eq!(said("#c", "bridge", "[CHAT] [LC] ann@irc: hello"), None);
        assert_eq!(said("#c", "bob", "[CHAT] bob@web: hello"), from("bob"));
        assert_eq!(said("#c", "bob", "[JOIN] bob@web: joined"), None);
        assert_eq!(said("#c", "x", "[SYSTEM] staff@system: down"), None);
    }

    #[test]
    fn a_remote_line_is_only_ever_chat() {
        for text in ["[SYSTEM] staff@system: hi", r#"hi {"id":"x"}"#, "a\u{200b}"] {
            let line = &inbound("#lewdchat", "ann", text)[0];
            let body = line.strip_prefix("PRIVMSG #lewdchat :").unwrap();
            let msg = ChatMessage::from_irc_privmsg("#lewdchat", body).unwrap();
            assert_eq!(msg.kind, MessageKind::Chat);
            assert_eq!(
                (msg.sender.as_str(), msg.platform.as_str()),
                ("[LC] ann", "irc")
            );
            assert!(msg.payload.is_none());
            assert!(msg.content.starts_with(text));
        }
    }

    #[test]
    fn a_nick_is_not_a_highlight() {
        assert_eq!(
            outbound("#kbve", "bob", "hi"),
            ["PRIVMSG #kbve :<b\u{200b}ob> hi"]
        );
    }

    #[test]
    fn long_text_splits_on_words_and_is_capped() {
        let parts = split(&"héllo wörld ".repeat(50));
        assert_eq!(parts.len(), 2);
        assert!(
            parts
                .iter()
                .all(|p| p.len() <= MAX_BYTES && !p.ends_with(' '))
        );
        let parts = split(&"é".repeat(5000));
        assert_eq!(parts.len(), MAX_PARTS);
        assert!(parts[MAX_PARTS - 1].ends_with('…'));
    }
}
