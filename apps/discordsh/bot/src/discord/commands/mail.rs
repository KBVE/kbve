use jiff::Timestamp;
use poise::CreateReply;
use poise::serenity_prelude as serenity;
use serde::Deserialize;
use tracing::warn;

use crate::discord::bot::{Context, Error};

const INBOX_URL: &str = "https://herbmail.com/inbox";
const THREAD_LIMIT: u8 = 10;
const SUBJECT_MAX: usize = 80;
const COLOR: u32 = 0x4CAF50;

#[derive(Debug, Deserialize)]
struct Inbox {
    linked: bool,
    address: Option<String>,
    threads: Vec<Thread>,
}

#[derive(Debug, Deserialize)]
struct Thread {
    subject: Option<String>,
    participants: Vec<String>,
    message_count: u32,
    last_activity: String,
    last_direction: String,
    has_failure: bool,
}

/// Your latest herbmail threads, shown only to you.
#[poise::command(slash_command)]
pub async fn mail(ctx: Context<'_>) -> Result<(), Error> {
    let Some(cfg) = ctx.data().app.windmill.clone() else {
        ctx.send(
            CreateReply::default()
                .content("Mail is not configured on this bot.")
                .ephemeral(true),
        )
        .await?;
        return Ok(());
    };

    ctx.defer_ephemeral().await?;

    let reply = match cfg.mail_threads(ctx.author().id.get(), THREAD_LIMIT).await {
        Ok(value) => match serde_json::from_value::<Inbox>(value) {
            Ok(inbox) => render(&inbox),
            Err(e) => {
                warn!(error = %e, "mail inbox did not parse");
                CreateReply::default().content("Your inbox could not be read right now.")
            }
        },
        Err(e) => {
            warn!(error = %e, user = %ctx.author().name, "mail inbox read failed");
            CreateReply::default().content(format!("Your inbox could not be read: {e}"))
        }
    };
    ctx.send(reply.ephemeral(true)).await?;
    Ok(())
}

fn render(inbox: &Inbox) -> CreateReply {
    let open = serenity::CreateActionRow::Buttons(vec![
        serenity::CreateButton::new_link(INBOX_URL).label("Open herbmail"),
    ]);

    if !inbox.linked {
        return CreateReply::default()
            .content(
                "No herbmail account is linked to this Discord account. \
                 Sign in at herbmail.com with Discord and your inbox will show here.",
            )
            .components(vec![open]);
    }

    let title = match &inbox.address {
        Some(a) => format!("📬 {a}"),
        None => "📬 Inbox".to_owned(),
    };
    let description = if inbox.threads.is_empty() {
        "Nothing here yet.".to_owned()
    } else {
        inbox
            .threads
            .iter()
            .map(thread_line)
            .collect::<Vec<_>>()
            .join("\n")
    };

    let embed = serenity::CreateEmbed::new()
        .title(title)
        .url(INBOX_URL)
        .description(description)
        .color(COLOR)
        .footer(serenity::CreateEmbedFooter::new(format!(
            "Latest {} threads · only you can see this",
            inbox.threads.len()
        )));

    CreateReply::default().embed(embed).components(vec![open])
}

fn thread_line(t: &Thread) -> String {
    let arrow = if t.last_direction == "out" {
        "↗"
    } else {
        "↘"
    };
    let warn = if t.has_failure { " ⚠️" } else { "" };
    let subject = clean(t.subject.as_deref().unwrap_or("(no subject)"), SUBJECT_MAX);
    let who = clean(&t.participants.join(", "), 60);
    let when = t
        .last_activity
        .parse::<Timestamp>()
        .map(|d| format!("<t:{}:R>", d.as_second()))
        .unwrap_or_default();
    let count = if t.message_count > 1 {
        format!(" ({})", t.message_count)
    } else {
        String::new()
    };
    format!("{arrow} **{subject}**{count}{warn}\n  {who} · {when}")
}

/// Subjects and addresses come from strangers' mail: strip markdown so one
/// cannot restyle the embed or ping through it, then cap the length.
fn clean(s: &str, max: usize) -> String {
    let plain: String = s
        .chars()
        .filter(|c| {
            !matches!(
                c,
                '*' | '_' | '`' | '~' | '|' | '<' | '>' | '@' | '\n' | '\r'
            )
        })
        .collect();
    let plain = plain.trim();
    if plain.chars().count() <= max {
        return plain.to_owned();
    }
    let cut: String = plain.chars().take(max - 1).collect();
    format!("{cut}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thread(subject: Option<&str>) -> Thread {
        Thread {
            subject: subject.map(str::to_owned),
            participants: vec!["a@example.com".to_owned()],
            message_count: 3,
            last_activity: "2026-10-02T15:15:43.419154+00:00".to_owned(),
            last_direction: "in".to_owned(),
            has_failure: false,
        }
    }

    #[test]
    fn clean_strips_markdown_and_mentions() {
        assert_eq!(clean("**hi** <@123> `x`", 80), "hi 123 x");
    }

    #[test]
    fn clean_caps_on_char_boundary() {
        let out = clean(&"é".repeat(200), 10);
        assert_eq!(out.chars().count(), 10);
        assert!(out.ends_with('…'));
    }

    #[test]
    fn thread_line_renders_relative_time_and_count() {
        let line = thread_line(&thread(Some("Hello")));
        assert!(line.starts_with("↘ **Hello** (3)"));
        assert!(line.contains("<t:1790954143:R>"));
    }

    #[test]
    fn thread_line_without_subject() {
        assert!(thread_line(&thread(None)).contains("(no subject)"));
    }

    #[test]
    fn inbox_parses_the_windmill_shape() {
        let v = serde_json::json!({
            "linked": true,
            "address": "h0lybyte@herbmail.com",
            "threads": [{
                "thread_id": "t1", "subject": "Hi", "participants": ["x@y.z"],
                "message_count": 1, "last_activity": "2026-10-02T15:15:43+00:00",
                "last_direction": "out", "last_status": "sent", "has_failure": false
            }]
        });
        let inbox: Inbox = serde_json::from_value(v).unwrap();
        assert!(inbox.linked);
        assert_eq!(inbox.threads.len(), 1);
    }
}
