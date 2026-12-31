use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use bevy_chat::{ChatMessage, MessageKind};
use tokio::sync::broadcast::error::RecvError;
use uuid::Uuid;

use crate::state::AppState;
use crate::upstream::Space;

use super::chat::{self, Delivery, SendError};
use super::claim::{CLAIM_TTL, claims};
use super::door::{self, DoorContext};
use super::games;
use super::gate::Refusal;
use super::line::{Line, ReadError};
use super::post;
use super::presence;
use super::render::{Ink, Screen, Term, truncate, wrap_lines};

/// What a board screen lists: one digit to pick each. Asking the forum for
/// more had it render and decorate threads nobody could see.
const MAX_THREADS: i32 = 9;
const SPLASH_IDLE: Duration = Duration::from_secs(30);
const MAX_BODY_CHARS: usize = 6000;
const CLAIM_POLL: Duration = Duration::from_secs(5);
const CHAT_SCROLLBACK: usize = 200;
const MAX_DOOR_INPUT: usize = 64;
const MAX_STRAY_KEYS: usize = 5;
/// Fingerprints ride in `app_metadata`, which GoTrue copies into every token
/// it signs for the user, so the list stays short.
const SAY_PROMPT_LEN: usize = 5;
const KEY_ESC: u8 = 0x1B;
const KEY_CR: u8 = 0x0D;
const KEY_BS: u8 = 0x08;
const KEY_DEL: u8 = 0x7F;

struct Account {
    user_id: String,
    username: String,
}

/// One caller's whole visit: negotiation is already done, this drives the menus.
pub struct Session<L> {
    conn: L,
    screen: Screen,
    id: Uuid,
    user: Option<Account>,
    ssh_key: Option<String>,
    guest_idle: Duration,
    state: Arc<AppState>,
}

type Flow = Result<(), ReadError>;

enum Paged {
    Back,
    Reply,
}

enum Tick {
    Incoming(Result<ChatMessage, RecvError>),
    Key(u8),
}

impl<L: Line> Session<L> {
    pub fn new(conn: L, term: Term, width: usize, height: usize, state: Arc<AppState>) -> Self {
        let id = Uuid::new_v4();
        presence::join(id, term);
        let guest_idle = conn.idle_timeout();
        Self {
            conn,
            screen: Screen::new(term, width, height),
            id,
            user: None,
            ssh_key: None,
            guest_idle,
            state,
        }
    }

    pub async fn close(&mut self) {
        let _ = self.flush().await;
        self.conn.shutdown().await;
    }

    async fn flush(&mut self) -> Flow {
        let bytes = self.screen.take();
        if bytes.is_empty() {
            return Ok(());
        }
        self.conn.write(&bytes).await.map_err(ReadError::Io)
    }

    /// One menu command. The Enter that terminated the caller's line is theirs
    /// to press, not an answer to the next screen, so it dies here.
    pub(super) async fn key(&mut self) -> Result<char, ReadError> {
        let b = self.conn.read_key().await?;
        if b != KEY_CR {
            self.conn.drain_buffered_eol();
        }
        self.follow_resize();
        Ok((b as char).to_ascii_uppercase())
    }

    async fn pause(&mut self) -> Flow {
        self.screen.nl().ink(Ink::Dim).text("press any key").reset();
        self.flush().await?;
        self.conn.read_key().await?;
        self.conn.drain_buffered_eol();
        self.follow_resize();
        Ok(())
    }

    /// Taken between keys rather than mid-draw, so the next screen is laid
    /// out whole at the new size.
    fn follow_resize(&mut self) {
        if let Some((width, height)) = self.conn.resized() {
            self.screen.resize(width, height);
        }
    }

    fn handle(&self) -> &str {
        self.user
            .as_ref()
            .map(|u| u.username.as_str())
            .unwrap_or("guest")
    }

    /// The SSH key this caller proved they hold, for remembering once they
    /// sign in another way.
    pub fn offer_key(&mut self, fingerprint: String) {
        self.ssh_key = Some(fingerprint);
    }

    pub async fn sign_in_by_key(&mut self, user_id: String) {
        self.adopt(user_id).await;
    }

    async fn adopt(&mut self, user_id: String) -> String {
        let username = self.name_for(&user_id).await;
        presence::rename(self.id, &username);
        self.user = Some(Account {
            user_id,
            username: username.clone(),
        });
        self.conn.set_idle_timeout(super::authed_idle());
        username
    }

    pub async fn run(&mut self) -> Flow {
        if self.user.is_none() && !self.splash().await? {
            return self.goodbye().await;
        }
        loop {
            self.main_menu().await?;
            match self.key().await? {
                'M' => self.boards().await?,
                'C' => self.chat_room().await?,
                'G' => self.games().await?,
                'W' => self.who().await?,
                'A' => self.account().await?,
                'L' => {
                    if self.user.is_some() {
                        self.logoff().await?;
                    } else {
                        self.login().await?;
                    }
                }
                'Q' => {
                    self.goodbye().await?;
                    return Ok(());
                }
                _ => {}
            }
        }
    }

    /// The only screen an unanswered connection ever sees: scanners index
    /// whatever lands here, so it names nothing past the door.
    async fn splash(&mut self) -> Result<bool, ReadError> {
        self.screen.clear().banner("K B V E   B B S");
        self.screen
            .nl()
            .ink(Ink::Body)
            .line("Welcome to the KBVE BBS.")
            .reset();
        if !self.conn.encrypted() {
            self.screen
                .nl()
                .warn("Telnet is not encrypted. Anything sent")
                .warn("here can be read in transit.");
        }
        self.screen
            .nl()
            .ink(Ink::Body)
            .text("Press ")
            .ink(Ink::Accent)
            .text("H")
            .ink(Ink::Body)
            .line(" to verify you are human.");
        self.screen.prompt("> ");
        self.flush().await?;
        // A connection that never answers held one of the board's sessions
        // for the whole guest idle allowance; scanners and slow sockets could
        // fill the board that way. The human check gets SPLASH_IDLE, and
        // only a caller who passes it gets the guest allowance.
        self.conn.set_idle_timeout(SPLASH_IDLE.min(self.guest_idle));
        for _ in 0..MAX_STRAY_KEYS {
            match self.key().await? {
                'H' => {
                    self.conn.set_idle_timeout(self.guest_idle);
                    return Ok(true);
                }
                'Q' => return Ok(false),
                _ => {}
            }
        }
        Ok(false)
    }

    async fn main_menu(&mut self) -> Flow {
        let handle = self.handle().to_string();
        self.screen.clear().banner("K B V E   B B S");
        self.screen.nl();
        self.screen.item('M', "Message boards");
        if chat::hub().is_some() {
            self.screen.item('C', "Chat");
        }
        self.screen.item('G', "Game doors");
        self.screen.item('W', "Who's online");
        self.screen.item('A', "Account");
        if self.user.is_some() {
            self.screen.item('L', "Log off");
        } else {
            self.screen.item('L', "Log in");
        }
        self.screen.item('Q', "Disconnect");
        self.screen
            .nl()
            .ink(Ink::Dim)
            .line(&format!("logged in as {handle}"))
            .reset();
        self.screen.prompt("command> ");
        self.flush().await
    }

    async fn boards(&mut self) -> Flow {
        let state = self.state.clone();
        let Some(forum) = state.forum.as_ref() else {
            return self.unavailable("message boards").await;
        };
        let spaces = match forum.spaces().await {
            Ok(rows) => rows,
            Err(e) => {
                tracing::warn!(error = %e, "[bbs] forum spaces failed");
                return self.unavailable("message boards").await;
            }
        };
        if spaces.is_empty() {
            return self.unavailable("message boards").await;
        }
        loop {
            self.screen.clear().banner("MESSAGE BOARDS");
            self.screen.nl();
            for (i, space) in spaces.iter().take(9).enumerate() {
                let label = truncate(&space.name, self.screen.width.saturating_sub(8));
                self.screen
                    .item(char::from_digit(i as u32 + 1, 10).unwrap_or('?'), &label);
            }
            self.screen.item('Q', "Back");
            self.screen.prompt("board> ");
            self.flush().await?;
            let k = self.key().await?;
            if k == 'Q' {
                return Ok(());
            }
            if let Some(idx) = k.to_digit(10).and_then(|d| d.checked_sub(1))
                && let Some(space) = spaces.get(idx as usize).cloned()
            {
                self.threads(&space).await?;
            }
        }
    }

    async fn threads(&mut self, space: &Space) -> Flow {
        loop {
            let state = self.state.clone();
            let Some(forum) = state.forum.as_ref() else {
                return self.unavailable("message boards").await;
            };
            let threads = match forum.threads(&space.id, MAX_THREADS).await {
                Ok(rows) => rows,
                Err(e) => {
                    tracing::warn!(error = %e, "[bbs] forum feed failed");
                    return self.unavailable("this board").await;
                }
            };

            self.screen.clear().banner(&space.name.to_ascii_uppercase());
            self.screen.nl();
            let width = self.screen.width.saturating_sub(8);
            if threads.is_empty() {
                self.screen.ink(Ink::Dim).line("  no posts yet").reset();
            }
            for (i, thread) in threads.iter().take(MAX_THREADS as usize).enumerate() {
                let label = truncate(&thread.title, width);
                self.screen
                    .item(char::from_digit(i as u32 + 1, 10).unwrap_or('?'), &label);
            }
            if self.user.is_some() {
                self.screen.item('N', "New post");
            } else {
                self.screen
                    .ink(Ink::Dim)
                    .line("  log in from the main menu to post")
                    .reset();
            }
            self.screen.item('Q', "Back");
            self.screen.prompt("read> ");
            self.flush().await?;
            let k = self.key().await?;
            if k == 'Q' {
                return Ok(());
            }
            if k == 'N' && self.user.is_some() {
                self.new_thread(space).await?;
                continue;
            }
            if let Some(idx) = k.to_digit(10).and_then(|d| d.checked_sub(1))
                && let Some(thread) = threads.get(idx as usize)
            {
                let id = thread.id.clone();
                let title = thread.title.clone();
                self.read_thread(&id, &title).await?;
            }
        }
    }

    async fn read_thread(&mut self, thread_id: &str, title: &str) -> Flow {
        loop {
            let state = self.state.clone();
            let Some(forum) = state.forum.as_ref() else {
                return self.unavailable("message boards").await;
            };
            let thread = match forum.thread(thread_id).await {
                Ok(Some(thread)) => thread,
                Ok(None) => return self.unavailable("that thread").await,
                Err(e) => {
                    tracing::warn!(error = %e, "[bbs] forum thread failed");
                    return self.unavailable("that thread").await;
                }
            };

            let width = self.screen.width.saturating_sub(1);
            let mut lines: Vec<String> = Vec::new();
            lines.push(format!("by {}", thread.author.username));
            lines.push(String::new());
            lines.extend(wrap_lines(clip(&thread.body), width));
            for comment in thread.comments.iter().take(50) {
                lines.push(String::new());
                lines.push(format!("--- {}", comment.author.username));
                lines.extend(wrap_lines(clip(&comment.body), width));
            }
            match self.pager(title, &lines).await? {
                Paged::Back => return Ok(()),
                // Fall back through the loop so the caller's own reply is on
                // screen when the thread redraws, rather than the copy that
                // was fetched before they wrote it.
                Paged::Reply => self.reply(&thread.id, title).await?,
            }
        }
    }

    /// A comment on an existing thread. Guests never reach here — the reply
    /// key is only offered once an account is claimed.
    async fn reply(&mut self, thread_id: &str, title: &str) -> Flow {
        let Some(account) = self.user.as_ref() else {
            return self.notice("log in to post").await;
        };
        let user_id = account.user_id.clone();
        let Some(body) = self.compose(&format!("REPLY: {title}")).await? else {
            return Ok(());
        };
        let body = post::sanitize_body(&body);
        if body.is_empty() {
            return self.notice("nothing to post").await;
        }
        let state = self.state.clone();
        if post::throttled(state.kv.as_deref(), &user_id).await {
            return self.notice("slow down - try again in a minute").await;
        }
        let Some(forum) = state.forum.as_ref().filter(|f| f.can_write()) else {
            return self.unavailable("message boards").await;
        };
        match forum.create_comment(&user_id, thread_id, &body).await {
            Ok(()) => self.notice("posted").await,
            Err(e) => {
                tracing::warn!(error = %e, "[bbs] forum comment failed");
                self.notice(&rpc_reason(&e)).await
            }
        }
    }

    /// A new thread in the board the caller is standing in.
    async fn new_thread(&mut self, space: &Space) -> Flow {
        let Some(account) = self.user.as_ref() else {
            return self.notice("log in to post").await;
        };
        let user_id = account.user_id.clone();
        let banner = format!("NEW POST: {}", space.name);
        let Some(title) = self
            .ask_line(&banner, "title> ", post::MAX_TITLE_LEN)
            .await?
        else {
            return Ok(());
        };
        let title = post::sanitize_title(&title);
        if title.is_empty() {
            return self.notice("a post needs a title").await;
        }
        let Some(body) = self.compose(&banner).await? else {
            return Ok(());
        };
        let body = post::sanitize_body(&body);
        if body.is_empty() {
            return self.notice("nothing to post").await;
        }
        let state = self.state.clone();
        if post::throttled(state.kv.as_deref(), &user_id).await {
            return self.notice("slow down - try again in a minute").await;
        }
        let Some(forum) = state.forum.as_ref().filter(|f| f.can_write()) else {
            return self.unavailable("message boards").await;
        };
        match forum
            .create_thread(&user_id, &space.id, &title, &body, post::THREAD_TYPE)
            .await
        {
            Ok(()) => self.notice("posted").await,
            Err(e) => {
                tracing::warn!(error = %e, "[bbs] forum thread write failed");
                self.notice(&rpc_reason(&e)).await
            }
        }
    }

    /// One line of text, edited in place. `None` when the caller backs out.
    async fn ask_line(
        &mut self,
        title: &str,
        label: &str,
        max: usize,
    ) -> Result<Option<String>, ReadError> {
        let mut input = String::new();
        loop {
            self.screen.clear().banner(&title.to_ascii_uppercase());
            self.screen
                .nl()
                .ink(Ink::Dim)
                .line("[enter] accept  [esc] cancel")
                .reset();
            let room = self.screen.width.saturating_sub(label.len() + 1);
            self.screen.prompt(label).text(tail(&input, room));
            self.flush().await?;
            match self.conn.read_key().await? {
                KEY_ESC => return Ok(None),
                KEY_CR => return Ok(Some(input)),
                KEY_BS | KEY_DEL => {
                    input.pop();
                }
                b @ 0x20..=0x7E if input.len() < max => input.push(b as char),
                _ => {}
            }
        }
    }

    /// A line-at-a-time body editor, the shape every board has used since
    /// callers typed into one at 300 baud. `None` when the post is abandoned.
    async fn compose(&mut self, title: &str) -> Result<Option<String>, ReadError> {
        let mut lines: Vec<String> = Vec::new();
        let mut input = String::new();
        let mut status = String::new();
        loop {
            self.draw_compose(title, &lines, &input, &status).await?;
            match self.conn.read_key().await? {
                KEY_ESC => return Ok(None),
                KEY_CR => {
                    status.clear();
                    let line = std::mem::take(&mut input);
                    match line.trim() {
                        "/a" | "/abort" => return Ok(None),
                        "/s" | "/send" | "." => {
                            let body = lines.join("\n");
                            if body.trim().is_empty() {
                                status = "nothing written yet".to_string();
                                continue;
                            }
                            return Ok(Some(body));
                        }
                        "/d" | "/del" => {
                            if lines.pop().is_none() {
                                status = "nothing to undo".to_string();
                            }
                        }
                        _ => {
                            let used: usize = lines.iter().map(|l| l.len() + 1).sum();
                            if used + line.len() > post::MAX_POST_LEN {
                                status = "post is full".to_string();
                            } else {
                                lines.push(line);
                            }
                        }
                    }
                }
                KEY_BS | KEY_DEL => {
                    input.pop();
                }
                b @ 0x20..=0x7E if input.len() < post::MAX_LINE_LEN => input.push(b as char),
                _ => {}
            }
        }
    }

    async fn draw_compose(
        &mut self,
        title: &str,
        lines: &[String],
        input: &str,
        status: &str,
    ) -> Flow {
        const EDIT_PROMPT: &str = "> ";
        let width = self.screen.width.saturating_sub(1);
        let rows = self.screen.height_hint().saturating_sub(9).max(4);
        self.screen.clear().banner(&title.to_ascii_uppercase());
        self.screen.nl().ink(Ink::Body);
        let wrapped: Vec<String> = lines
            .iter()
            .flat_map(|line| wrap_lines(line, width))
            .collect();
        for line in wrapped.iter().skip(wrapped.len().saturating_sub(rows)) {
            self.screen.line(line);
        }
        self.screen.reset();
        if !status.is_empty() {
            self.screen.nl().warn(status);
        }
        self.screen
            .nl()
            .ink(Ink::Dim)
            .line("[/s] send  [/d] undo line  [/a] or [esc] abort")
            .reset();
        let room = self.screen.width.saturating_sub(EDIT_PROMPT.len() + 1);
        self.screen.prompt(EDIT_PROMPT).text(tail(input, room));
        self.flush().await
    }

    async fn pager(&mut self, title: &str, lines: &[String]) -> Result<Paged, ReadError> {
        let per_page = self.screen.height_hint().saturating_sub(6).max(6);
        let mut offset = 0usize;
        loop {
            self.screen.clear().banner(&title.to_ascii_uppercase());
            self.screen.ink(Ink::Body);
            for line in lines.iter().skip(offset).take(per_page) {
                self.screen.line(line);
            }
            self.screen.reset();
            let more = offset + per_page < lines.len();
            let can_reply = self.user.is_some();
            match (more, can_reply) {
                (true, true) => self.screen.prompt("-more- [space] / [r] reply / [q] back "),
                (true, false) => self.screen.prompt("-more- [space] / [q] back "),
                (false, true) => self.screen.prompt("[r] reply / [q] back "),
                (false, false) => self.screen.prompt("[q] back "),
            };
            self.flush().await?;
            match self.key().await? {
                'Q' => return Ok(Paged::Back),
                'R' if can_reply => return Ok(Paged::Reply),
                _ if more => offset += per_page,
                _ => return Ok(Paged::Back),
            }
        }
    }

    /// Live `#general`, shared with Discord, Palworld and the web client.
    /// Guests read; only a claimed account may send.
    async fn chat_room(&mut self) -> Flow {
        let Some(hub) = chat::hub() else {
            return self.unavailable("chat").await;
        };
        self.chat_in(hub).await
    }

    async fn chat_in(&mut self, hub: &chat::ChatHub) -> Flow {
        let mut rx = hub.subscribe();
        let mut lines: VecDeque<String> = VecDeque::new();
        let mut input = String::new();

        for msg in hub.recent() {
            push_message(&mut lines, &msg);
        }
        if !hub.online().await {
            push_line(&mut lines, "-- relay offline --".to_string());
        }
        self.draw_chat(hub.channel(), &lines, &input).await?;
        // `read_key` is rebuilt for every message and restarts its own idle
        // clock, so the room keeps the caller's.
        let mut idle_until = tokio::time::Instant::now() + self.conn.idle_timeout();

        loop {
            // Keep the arms free of `self`: select! holds both futures alive
            // across the handler, so a `self` call here collides with the
            // borrow taken by `read_key`.
            let tick = tokio::select! {
                incoming = rx.recv() => Tick::Incoming(incoming),
                key = self.conn.read_key() => Tick::Key(key?),
                () = tokio::time::sleep_until(idle_until) => return Err(ReadError::Timeout),
            };
            if matches!(tick, Tick::Key(_)) {
                idle_until = tokio::time::Instant::now() + self.conn.idle_timeout();
            }

            match tick {
                Tick::Incoming(Ok(msg)) => push_message(&mut lines, &msg),
                Tick::Incoming(Err(RecvError::Lagged(n))) => {
                    push_line(&mut lines, format!("-- {n} message(s) skipped --"));
                }
                Tick::Incoming(Err(RecvError::Closed)) => return Ok(()),
                Tick::Key(KEY_ESC) => return Ok(()),
                Tick::Key(KEY_CR) => {
                    let text = std::mem::take(&mut input);
                    if text.trim().eq_ignore_ascii_case("/quit") {
                        return Ok(());
                    }
                    if !self.say(hub, &text, &mut lines).await {
                        input = text;
                    }
                }
                Tick::Key(KEY_BS | KEY_DEL) => {
                    input.pop();
                }
                Tick::Key(b'Q' | b'q') if self.user.is_none() => return Ok(()),
                Tick::Key(b @ 0x20..=0x7E) if self.user.is_some() => {
                    if input.len() < chat::MAX_CHAT_LEN {
                        input.push(b as char);
                    }
                }
                Tick::Key(_) => {}
            }

            self.draw_chat(hub.channel(), &lines, &input).await?;
        }
    }

    /// `false` when the caller should get their line back to try again, rather
    /// than watch it vanish into a notice they cannot act on.
    async fn say(&mut self, hub: &chat::ChatHub, text: &str, lines: &mut VecDeque<String>) -> bool {
        let Some(account) = self.user.as_ref() else {
            push_line(lines, "-- log in to chat --".to_string());
            return false;
        };
        let (user_id, username) = (account.user_id.clone(), account.username.clone());
        match hub.send(&user_id, &username, text).await {
            // The hub rebroadcasts an accepted line to every subscriber, this
            // session included, so it arrives through `rx` like any other.
            Ok(Delivery::Live) => true,
            // Held lines reach the room through `rx` like any other once the
            // relay is back, so the caller watches their own words land rather
            // than being handed a receipt.
            Ok(Delivery::Queued) => {
                push_line(lines, "-- holding, relay is reconnecting --".to_string());
                true
            }
            Err(SendError::Empty) => true,
            Err(SendError::Refused(why)) => {
                let notice = match why {
                    Refusal::TooFast => "slow down",
                    Refusal::Repeat => "you said that already",
                    Refusal::Muted => "you are muted",
                    Refusal::Link => "links are not allowed here",
                    Refusal::Word => "that line is not allowed here",
                };
                push_line(lines, format!("-- {notice} --"));
                false
            }
            Err(SendError::Offline) => {
                push_line(lines, "-- relay down, try again shortly --".to_string());
                false
            }
        }
    }

    async fn draw_chat(&mut self, channel: &str, lines: &VecDeque<String>, input: &str) -> Flow {
        let width = self.screen.width.saturating_sub(1);
        let rows = self.screen.height_hint().saturating_sub(8).max(4);
        self.screen
            .clear()
            .banner(&format!("CHAT {}", channel.to_ascii_uppercase()));
        self.screen.nl().ink(Ink::Body);
        // Wrap rather than clip: a clipped line is a line the caller cannot
        // read, and the room carries other people's words as well as theirs.
        // Wrapping first, then taking the last `rows`, keeps the newest text
        // on screen when one long message spans several lines.
        let wrapped: Vec<String> = lines
            .iter()
            .flat_map(|line| wrap_lines(line, width))
            .collect();
        for line in wrapped.iter().skip(wrapped.len().saturating_sub(rows)) {
            self.screen.line(line);
        }
        self.screen.reset();
        if self.user.is_some() {
            self.screen
                .nl()
                .ink(Ink::Dim)
                .line("[enter] send  [esc] back")
                .reset()
                .prompt("say> ")
                .text(tail(input, width.saturating_sub(SAY_PROMPT_LEN)));
        } else {
            self.screen
                .nl()
                .ink(Ink::Dim)
                .line("read only - choose [L] to log in")
                .reset()
                .prompt("[esc] back ");
        }
        self.flush().await
    }

    /// What the board hands a door about the caller. Rebuilt per open, so a
    /// door entered before signing in never holds a stale guest identity.
    fn door_context(&self) -> DoorContext {
        DoorContext::new(self.handle(), self.user.as_ref().map(|u| u.user_id.clone()))
    }

    /// `[G] Games` — the door menu.
    pub(super) async fn games(&mut self) -> Flow {
        const BLURB_INDENT: &str = "      ";
        loop {
            self.screen.clear().banner("DOORS");
            self.screen.nl();
            for entry in door::CATALOG {
                self.screen.item(entry.key, entry.name);
                let room = self.screen.width.saturating_sub(BLURB_INDENT.len() + 1);
                self.screen
                    .ink(Ink::Dim)
                    .text(BLURB_INDENT)
                    .line(&truncate(entry.blurb, room))
                    .reset();
            }
            self.screen.item('Q', "Back");
            self.screen.prompt("door> ");
            self.flush().await?;

            let key = self.key().await?;
            if key == 'Q' {
                return Ok(());
            }
            if let Some(entry) = door::find(key) {
                let mut game = entry.open(&self.door_context());
                self.play(game.as_mut()).await?;
            }
        }
    }

    /// One keypress per redraw, unless the door asks for a line. A door that
    /// wants a quantity gets the caller's editing here rather than each door
    /// growing its own digit buffer.
    pub(super) async fn play(&mut self, game: &mut (dyn games::Game + Send)) -> Flow {
        let mut input = String::new();
        loop {
            let title = game.title().to_string();
            self.screen.clear().banner(&title);
            game.draw(&mut self.screen);
            let prompt = game.prompt().map(str::to_string);
            if let Some(label) = &prompt {
                let room = self.screen.width.saturating_sub(label.len() + 1);
                self.screen.prompt(label).text(tail(&input, room));
            }
            self.flush().await?;

            if prompt.is_none() {
                input.clear();
                if game.on_key(self.key().await?) == games::Flow::Exit
                    && (!game.at_stake() || self.confirm_leave(&title).await?)
                {
                    return Ok(());
                }
                continue;
            }

            match self.conn.read_key().await? {
                KEY_CR => {
                    let line = std::mem::take(&mut input);
                    if game.on_line(line.trim()) == games::Flow::Exit {
                        return Ok(());
                    }
                }
                KEY_ESC => {
                    input.clear();
                    if game.on_line("") == games::Flow::Exit {
                        return Ok(());
                    }
                }
                KEY_BS | KEY_DEL => {
                    input.pop();
                }
                b @ 0x20..=0x7E if input.len() < MAX_DOOR_INPUT => input.push(b as char),
                _ => {}
            }
        }
    }

    async fn confirm_leave(&mut self, title: &str) -> Result<bool, ReadError> {
        self.screen.clear().banner(title);
        self.screen
            .nl()
            .warn("Exit the game? This run is not saved and will be lost.")
            .nl();
        self.screen.item('Y', "Exit game");
        self.screen
            .ink(Ink::Dim)
            .line("  any other key keeps playing")
            .reset();
        self.screen.prompt("exit> ");
        self.flush().await?;
        Ok(self.key().await? == 'Y')
    }

    async fn who(&mut self) -> Flow {
        let callers = presence::callers();
        self.screen.clear().banner("WHO'S ONLINE");
        self.screen.nl().ink(Ink::Body);
        for caller in callers.iter().take(20) {
            let mins = caller.connected_at.elapsed().as_secs() / 60;
            let kind = match caller.term {
                Term::Petscii => "petscii",
                Term::Ansi => "ansi",
            };
            self.screen.line(&format!(
                "{:<16} {:<8} {:>3}m",
                truncate(&caller.handle, 16),
                kind,
                mins
            ));
        }
        self.screen.reset();
        self.pause().await
    }

    async fn account(&mut self) -> Flow {
        self.screen.clear().banner("ACCOUNT");
        self.screen.nl().ink(Ink::Body);
        match self.user.as_ref() {
            None => {
                self.screen
                    .line("not logged in")
                    .nl()
                    .line("choose [L] from the main menu");
            }
            Some(account) => {
                let username = account.username.clone();
                let user_id = account.user_id.clone();
                self.screen.line(&format!("handle   {username}"));
                let balance = match (self.state.wallet.as_ref(), Uuid::parse_str(&user_id)) {
                    (Some(wallet), Ok(uuid)) => wallet.balance(uuid).await.ok(),
                    _ => None,
                };
                match balance {
                    Some(row) => {
                        self.screen.line(&format!("credits  {}", row.credits));
                        self.screen.line(&format!("khash    {}", row.khash));
                    }
                    None => {
                        self.screen.line("credits  unavailable");
                    }
                }
                if !self.forget_keys(&user_id).await? {
                    return Ok(());
                }
            }
        }
        self.screen.reset();
        self.pause().await
    }

    async fn login(&mut self) -> Flow {
        let Some(slot) = claims().create(self.id, self.ssh_key.clone()) else {
            self.screen
                .clear()
                .banner("LOG IN")
                .nl()
                .warn("too many logins in flight, try again shortly");
            return self.pause().await;
        };
        let url =
            std::env::var("BBS_CLAIM_URL").unwrap_or_else(|_| "https://kbve.com/bbs/".to_string());
        let mins = CLAIM_TTL.as_secs() / 60;

        self.screen.clear().banner("LOG IN");
        self.screen
            .nl()
            .ink(Ink::Body)
            .line("Open this page on any device:")
            .nl()
            .ink(Ink::Accent)
            .line(&format!("  {url}"))
            .nl()
            .ink(Ink::Body)
            .line("and enter this code:")
            .nl();
        self.screen
            .ink(Ink::Head)
            .reverse(true)
            .line(&format!("  {}  ", slot.code))
            .reverse(false);
        self.screen
            .nl()
            .ink(Ink::Dim)
            .line(&format!("expires in {mins} minutes"))
            .line("press any key to cancel")
            .reset();
        self.flush().await?;

        let user_id = loop {
            let claimed = tokio::select! {
                claimed = slot.wait(CLAIM_POLL) => claimed,
                key = self.conn.read_key() => {
                    claims().cancel(&slot);
                    key?;
                    return Ok(());
                }
            };
            if let Some(user_id) = claimed {
                break user_id;
            }
            if slot.expired() {
                claims().cancel(&slot);
                self.screen.nl().warn("code expired");
                return self.pause().await;
            }
        };

        let username = self.adopt(user_id.clone()).await;
        self.screen
            .nl()
            .ink(Ink::Prompt)
            .line(&format!("welcome back, {username}"))
            .reset();
        if self.ssh_key.is_some() {
            let host = std::env::var("BBS_PUBLIC_HOST").unwrap_or_else(|_| "bbs.kbve.com".into());
            if slot.key_saved() {
                self.screen
                    .nl()
                    .ink(Ink::Body)
                    .line("This SSH key now signs you in. Connect with:")
                    .ink(Ink::Accent)
                    .line(&format!("  ssh {username}@{host}"))
                    .reset();
            } else {
                self.screen
                    .nl()
                    .ink(Ink::Dim)
                    .line("To sign in with this SSH key next time, tick")
                    .line("\"remember this SSH key\" when you enter the code.")
                    .reset();
            }
        }
        self.pause().await
    }

    /// Whether the account screen still needs its own keypress to dismiss.
    async fn forget_keys(&mut self, user_id: &str) -> Result<bool, ReadError> {
        let state = self.state.clone();
        let Some(profiles) = state.profiles.as_ref() else {
            return Ok(true);
        };
        let count = match profiles.ssh_keys(user_id).await {
            Ok(keys) => keys.len(),
            Err(_) => return Ok(true),
        };
        self.screen
            .ink(Ink::Body)
            .line(&format!("ssh keys {count} remembered"));
        if count == 0 {
            return Ok(true);
        }
        self.screen
            .prompt("[F] forget them, any other key to go back> ");
        self.flush().await?;
        if self.key().await? != 'F' {
            return Ok(false);
        }
        self.screen.nl().nl();
        match profiles.set_ssh_keys(user_id, &[]).await {
            Ok(()) => {
                self.screen.ink(Ink::Prompt).line("forgotten").reset();
            }
            Err(e) => {
                tracing::warn!(error = %e, "[bbs] ssh key forget failed");
                self.screen
                    .warn("could not forget the keys, try again later");
            }
        }
        Ok(true)
    }

    async fn logoff(&mut self) -> Flow {
        self.user = None;
        self.conn.set_idle_timeout(self.guest_idle);
        presence::rename(self.id, "guest");
        self.screen.clear().banner("LOG OFF").nl().ink(Ink::Body);
        self.screen.line("session cleared");
        self.screen.reset();
        self.pause().await
    }

    async fn goodbye(&mut self) -> Flow {
        self.screen
            .clear()
            .banner("73's")
            .nl()
            .ink(Ink::Body)
            .line("NO CARRIER")
            .reset();
        self.flush().await
    }

    /// A one-screen result the caller acknowledges, used by the write paths
    /// where the outcome is the only thing worth drawing.
    async fn notice(&mut self, what: &str) -> Flow {
        self.screen.clear().banner("NOTICE").nl().ink(Ink::Body);
        for line in wrap_lines(what, self.screen.width.saturating_sub(1)) {
            self.screen.line(&line);
        }
        self.screen.reset();
        self.pause().await
    }

    async fn unavailable(&mut self, what: &str) -> Flow {
        self.screen
            .clear()
            .banner("OFFLINE")
            .nl()
            .warn(&format!("{what} is unavailable right now"));
        self.pause().await
    }

    async fn name_for(&self, user_id: &str) -> String {
        match self.state.profiles.as_ref() {
            Some(profiles) => profiles
                .get_username_by_id(user_id)
                .await
                .ok()
                .flatten()
                .unwrap_or_else(|| "anon".to_string()),
            None => "anon".to_string(),
        }
    }
}

#[cfg(test)]
impl<L: Line> Session<L> {
    pub(super) fn sign_in_for_tests(&mut self, user_id: &str, username: &str) {
        self.user = Some(Account {
            user_id: user_id.to_string(),
            username: username.to_string(),
        });
    }

    pub(super) async fn pager_for_tests(&mut self, title: &str, lines: &[String]) {
        let _ = self.pager(title, lines).await;
    }

    pub(super) async fn compose_for_tests(&mut self, title: &str) -> Option<String> {
        self.compose(title).await.ok().flatten()
    }

    pub(super) async fn draw_chat_for_tests(&mut self, channel: &str, line: &str) {
        let mut lines = VecDeque::new();
        lines.push_back(line.to_string());
        let _ = self.draw_chat(channel, &lines, "").await;
    }

    pub(super) async fn chat_for_tests(&mut self, hub: &chat::ChatHub) -> Flow {
        self.chat_in(hub).await
    }

    pub(super) async fn login_for_tests(&mut self) -> Flow {
        self.login().await
    }
}

impl<L> Drop for Session<L> {
    fn drop(&mut self) {
        presence::leave(self.id);
    }
}

fn push_line(lines: &mut VecDeque<String>, text: String) {
    if lines.len() >= CHAT_SCROLLBACK {
        lines.pop_front();
    }
    lines.push_back(text);
}

fn push_message(lines: &mut VecDeque<String>, msg: &ChatMessage) {
    let text = match msg.kind {
        MessageKind::Chat => format!("<{}/{}> {}", msg.sender, msg.platform, msg.content),
        _ => format!("* {}", msg.content),
    };
    // The relay stores `@` fullwidth, which the ASCII-only screen would blank.
    let text = text.replace('\u{ff20}', "@");
    push_line(lines, text);
}

/// Keep the caret end of a caller's own line visible. A prompt that clips from
/// the front hides what they are typing right now, which is the one part they
/// need to see.
fn tail(input: &str, width: usize) -> &str {
    if input.len() <= width {
        return input;
    }
    match input.char_indices().nth(input.chars().count() - width) {
        Some((idx, _)) => &input[idx..],
        None => input,
    }
}

/// The forum service answers a refusal as `{"error": ...}`. A caller who
/// tripped a rule wants the rule, not any wrapper around it.
pub(crate) fn rpc_reason(error: &str) -> String {
    let body = serde_json::from_str::<serde_json::Value>(error).ok();
    let inner = body
        .as_ref()
        .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_string));
    // A forum that marks a refusal sends only the rule; an older one sent the
    // whole PostgREST answer, which postgrest_message digs into. Anything
    // else -- a fault, a transport error -- is not the author's to read.
    let marked = body
        .as_ref()
        .filter(|v| v.get("refused").and_then(|r| r.as_bool()) == Some(true))
        .and(inner.clone());
    match marked.or_else(|| postgrest_message(inner.as_deref().unwrap_or(error))) {
        Some(reason) if !reason.trim().is_empty() => reason.trim().to_string(),
        _ => "the board refused that post".to_string(),
    }
}

fn postgrest_message(error: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(
        error
            .rsplit_once("\u{2192} ")
            .map(|(_, tail)| tail)
            .unwrap_or(error),
    )
    .ok()
    .and_then(|v| {
        v.get("message")
            .and_then(|m| m.as_str())
            .map(str::to_string)
    })
}

fn clip(body: &str) -> &str {
    match body.char_indices().nth(MAX_BODY_CHARS) {
        Some((idx, _)) => &body[..idx],
        None => body,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mention_shows_its_at_sign() {
        let msg = ChatMessage {
            kind: MessageKind::Chat,
            sender: "ann".into(),
            platform: "web".into(),
            channel: "#general".into(),
            content: chat::sanitize_content("hi @holy"),
            payload: None,
        };
        let mut lines = VecDeque::new();
        push_message(&mut lines, &msg);
        assert_eq!(lines[0], "<ann/web> hi @holy");
    }
}
