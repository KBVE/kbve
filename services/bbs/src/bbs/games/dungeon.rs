use super::text::{bar, meter, strip_markup};
use crate::bbs::render::{Ink, Screen, key_rows, truncate, wrap_lines};

const METER_WIDTH: usize = 10;
/// Below this the side panel would squeeze the room text to a sliver, so the
/// sheet folds away and the status strip carries the essentials.
const SIDE_PANEL_MIN: usize = 72;
const SIDE_WIDTH: usize = 22;
const GUTTER: &str = " | ";
/// The last thing that happened always shows, even when it costs a scroll.
const MIN_LOG_LINES: usize = 1;
/// Banner, the blank under it, and the blank plus prompt line at the bottom.
const CHROME_ROWS: usize = 6;

/// The strip every dungeon screen opens with, whatever view is up.
#[derive(Default)]
pub struct Status {
    pub name: String,
    pub class: String,
    pub level: u8,
    pub hp: i32,
    pub max_hp: i32,
    pub xp: u32,
    pub xp_to_next: u32,
    pub gold: i32,
    pub depth: i32,
}

/// One foe as the BBS needs to draw it.
pub struct Actor {
    pub name: String,
    pub level: u8,
    pub hp: i32,
    pub max_hp: i32,
}

/// Terminal-facing view of a dungeon turn. The extracted game crate maps
/// its `SessionState` onto this; nothing here knows about Discord.
#[derive(Default)]
pub struct Frame {
    pub status: Status,
    /// The character panel, as label/value rows. Only drawn where the
    /// terminal is wide enough to keep it beside the room.
    pub sheet: Vec<(String, String)>,
    pub room_name: String,
    pub room_text: String,
    pub enemies: Vec<Actor>,
    pub log: Vec<String>,
    /// What this room accepts, kept apart from the screens that are always
    /// on offer so the choice that matters is never lost among them.
    pub actions: Vec<(char, String)>,
    pub menu: Vec<(char, String)>,
    pub footer: String,
    /// The key that ends the game, kept in the footer bar away from the
    /// moves so it cannot be read as one of them.
    pub exit: Option<(char, String)>,
    /// What the engine last refused, drawn where the caller is looking.
    pub notice: Option<String>,
}

type Cell = (Ink, String);

const STATUS_GAP: usize = 3;

fn status_rows_for(status: &Status, screen_width: usize) -> Vec<Vec<Cell>> {
    let hp_ink = if status.hp * 4 <= status.max_hp {
        Ink::Warn
    } else {
        Ink::Prompt
    };
    let segments: [Cell; 6] = [
        (Ink::Accent, strip_markup(&status.name)),
        (Ink::Body, format!("{} lv {}", status.class, status.level)),
        (hp_ink, meter("HP", status.hp, status.max_hp, METER_WIDTH)),
        (Ink::Body, format!("XP {}/{}", status.xp, status.xp_to_next)),
        (Ink::Accent, format!("gold {}", status.gold)),
        (Ink::Dim, format!("depth {}", status.depth)),
    ];
    let width = screen_width.saturating_sub(1);
    let mut rows: Vec<Vec<Cell>> = Vec::new();
    let mut used = 0;
    for (ink, text) in segments {
        let text = truncate(&text, width.saturating_sub(1));
        if used > 0 && used + STATUS_GAP + text.len() > width {
            used = 0;
        }
        if used == 0 {
            rows.push(Vec::new());
            used = 1 + text.len();
        } else {
            used += STATUS_GAP + text.len();
        }
        rows.last_mut().expect("row pushed above").push((ink, text));
    }
    rows
}

/// Lines the strip takes at this width, for screens that budget their rows.
pub fn status_height(status: &Status, screen_width: usize) -> usize {
    status_rows_for(status, screen_width).len()
}

pub fn draw_status(screen: &mut Screen, status: &Status) {
    screen.nl();
    for row in status_rows_for(status, screen.width) {
        for (i, (ink, text)) in row.iter().enumerate() {
            let lead = if i == 0 { 1 } else { STATUS_GAP };
            screen.text(&" ".repeat(lead)).ink(*ink).text(text).reset();
        }
        screen.nl();
    }
    screen.rule();
}

fn room_cells(frame: &Frame, width: usize) -> Vec<Cell> {
    let mut out = Vec::new();
    if !frame.room_name.is_empty() {
        out.push((
            Ink::Accent,
            truncate(&strip_markup(&frame.room_name).to_uppercase(), width),
        ));
    }
    for line in wrap_lines(&strip_markup(&frame.room_text), width) {
        out.push((Ink::Body, line));
    }
    if !frame.enemies.is_empty() {
        out.push((Ink::Body, String::new()));
        out.push((Ink::Warn, "FOES".to_string()));
        for foe in &frame.enemies {
            let tail = format!(
                "  lv {}  {} {}/{}",
                foe.level,
                bar(foe.hp, foe.max_hp, METER_WIDTH),
                foe.hp.max(0),
                foe.max_hp
            );
            let room = width.saturating_sub(tail.len() + 2).max(6);
            let name = truncate(&strip_markup(&foe.name), room);
            out.push((
                Ink::Body,
                truncate(&format!("  {name:<room$}{tail}"), width),
            ));
        }
    }
    out
}

/// The newest log entries that fit in `budget` lines, oldest first.
fn log_cells(log: &[String], width: usize, budget: usize) -> Vec<Cell> {
    let mut lines: Vec<String> = Vec::new();
    for entry in log.iter().rev() {
        let wrapped = wrap_lines(&strip_markup(entry), width.saturating_sub(2));
        if lines.len() + wrapped.len() > budget {
            break;
        }
        for line in wrapped.into_iter().rev() {
            lines.push(format!("  {line}"));
        }
    }
    let mut out: Vec<Cell> = lines.into_iter().rev().map(|l| (Ink::Dim, l)).collect();
    if !out.is_empty() {
        out.insert(0, (Ink::Accent, "LOG".to_string()));
        out.insert(0, (Ink::Body, String::new()));
    }
    out
}

fn sheet_cells(sheet: &[(String, String)]) -> Vec<Cell> {
    let mut out = vec![(Ink::Accent, "CHARACTER".to_string())];
    for (label, value) in sheet {
        out.push((
            Ink::Body,
            truncate(
                &format!("{label:<8}{}", strip_markup(value)),
                SIDE_WIDTH - 1,
            ),
        ));
    }
    out
}

/// Render a dungeon turn into the caller's terminal.
pub fn draw_frame(screen: &mut Screen, frame: &Frame) {
    draw_status(screen, &frame.status);

    let wide = screen.width >= SIDE_PANEL_MIN;
    let full = screen.width.saturating_sub(1);
    let body_width = if wide {
        full.saturating_sub(SIDE_WIDTH + GUTTER.len())
    } else {
        full.saturating_sub(1)
    };

    let actions: Vec<(char, &str)> = frame
        .actions
        .iter()
        .map(|(k, l)| (*k, l.as_str()))
        .collect();
    let menu: Vec<(char, &str)> = frame.menu.iter().map(|(k, l)| (*k, l.as_str())).collect();
    let footer_rows = key_rows(&actions, screen.width)
        + key_rows(&menu, screen.width)
        + footer_bar_rows(frame, screen.width)
        + usize::from(frame.notice.is_some())
        + 1;

    let mut body = room_cells(frame, body_width);
    let fixed = CHROME_ROWS + status_rows_for(&frame.status, screen.width).len() + 1 + footer_rows;
    // The log is what gives way when the room runs long: everything else on
    // the screen is something the caller has to read to make the next move.
    let budget = screen
        .height_hint()
        .saturating_sub(fixed + body.len() + 2)
        .max(MIN_LOG_LINES);
    body.extend(log_cells(&frame.log, body_width, budget));

    if wide {
        let side = sheet_cells(&frame.sheet);
        for row in 0..body.len().max(side.len()) {
            let (left_ink, left) = side.get(row).cloned().unwrap_or((Ink::Body, String::new()));
            screen
                .ink(left_ink)
                .text(&format!(" {left:<width$}", width = SIDE_WIDTH - 1))
                .ink(Ink::Dim)
                .text(GUTTER);
            match body.get(row) {
                Some((ink, text)) => screen.ink(*ink).line(text),
                None => screen.nl(),
            };
        }
    } else {
        for (ink, text) in &body {
            screen.ink(*ink).line(&format!(" {text}"));
        }
    }
    screen.reset();

    if let Some(notice) = &frame.notice {
        screen.ink(Ink::Warn);
        for line in wrap_lines(&strip_markup(notice), full.saturating_sub(1)) {
            screen.line(&format!(" {line}"));
        }
        screen.reset();
    }
    screen.rule();
    screen.keys(&actions);
    screen.keys(&menu);
    draw_footer_bar(screen, frame);
}

fn exit_hint(key: char, label: &str) -> String {
    format!("[{key}] {label}")
}

/// A rule, then the save note on the left and the exit key on the right.
/// When both will not share a line the exit key takes its own.
fn footer_bar_rows(frame: &Frame, screen_width: usize) -> usize {
    if frame.footer.is_empty() && frame.exit.is_none() {
        return 0;
    }
    let width = screen_width.saturating_sub(1);
    let exit = frame
        .exit
        .as_ref()
        .map_or(0, |(k, l)| exit_hint(*k, l).len());
    let shares = 1 + frame.footer.len() + 2 + exit <= width;
    if frame.footer.is_empty() || frame.exit.is_none() || shares {
        2
    } else {
        3
    }
}

fn draw_footer_bar(screen: &mut Screen, frame: &Frame) {
    if frame.footer.is_empty() && frame.exit.is_none() {
        return;
    }
    let width = screen.width.saturating_sub(1);
    screen.rule();
    let note = truncate(&frame.footer, width.saturating_sub(1));
    let Some((key, label)) = &frame.exit else {
        screen.ink(Ink::Dim).line(&format!(" {note}")).reset();
        return;
    };
    let hint = exit_hint(*key, label);
    let mut used = 0;
    if !note.is_empty() {
        screen.ink(Ink::Dim).text(&format!(" {note}")).reset();
        used = 1 + note.len();
        if used + 2 + hint.len() > width {
            screen.nl();
            used = 0;
        }
    }
    let pad = width.saturating_sub(used + hint.len()).max(1);
    screen
        .text(&" ".repeat(pad))
        .ink(Ink::Prompt)
        .text("[")
        .ink(Ink::Accent)
        .text(&key.to_string())
        .ink(Ink::Prompt)
        .text("] ")
        .ink(Ink::Body)
        .line(label)
        .reset();
}
