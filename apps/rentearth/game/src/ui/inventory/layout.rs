//! Where each window, grid and slot of the bag's screen lies.

use crate::items::gear::Slot;
use crate::ui::language::{self};
use crate::ui::settings::Settings;
use crate::ui::{self, PAD, TABS, TITLE, Windows};
use kbve_i18n::I18n;
use kbve_proto::kbve::vehicle::v1::{Bay, BayCell, Vehicle, fitted::At};

use super::*;

/// Where the screen lies on the window, in logical pixels.
#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub(super) left: f32,
    pub(super) top: f32,
    /// The drone's case's top-left.
    pub(super) case: Vec2,
    pub(super) tab: Tab,
    /// An open store's top-left, and its cells across and down.
    pub(super) stash: Option<(Vec2, (u16, u16))>,
    /// The open store's hold's list: its top-left, and how many rows.
    pub(super) hold: Option<(Vec2, usize)>,
}

/// The windows' names, as their places are kept.
pub(super) const BAG_WINDOW: &str = "bag";
pub(super) const CASE_WINDOW: &str = "drone-case";
pub(super) const STASH_WINDOW: &str = "store";
pub(super) const HOLD_WINDOW: &str = "hold";
/// The hold's list: how wide, how tall a row, the room its count takes, and
/// how many rows it shows.
pub(super) const HOLD_W: f32 = 320.0;
pub(super) const HOLD_ROW: f32 = 28.0;
pub(super) const HOLD_HEAD: f32 = 24.0;
pub(super) const HOLD_SEARCH: f32 = 34.0;
/// Letters a hold row's line takes before it is cut, at its 12 px face.
pub(super) const ROW_LETTERS: usize = 30;
pub(super) const HOLD_ROWS: usize = 12;

/// What the settings tab sets; the window's own are the menu's.
const LISTED: [Choice; 6] = [
    Choice::TextSpeed,
    Choice::AutoSpeed,
    Choice::Skip,
    Choice::View,
    Choice::Shadows,
    Choice::Still,
];

impl Layout {
    /// Where the panels stand in a window: where they were put, or the bag
    /// to the right under the HUD and the case beside it.
    pub(super) fn of(
        window: &Window,
        windows: &Windows,
        tab: Tab,
        stash: Option<(u16, u16)>,
        hold: Option<usize>,
    ) -> Self {
        ui::fit(window);
        let room = ui::room(window);
        let (w, h) = Self::size();
        let home = Vec2::new(
            (room.x - w - 24.0).max(8.0),
            ((room.y - h) / 2.0).clamp(8.0, 64.0),
        );
        let bag = windows.place(BAG_WINDOW, home, Vec2::new(w, h), room);
        // Left of `next`, or right of the bag where there is no room on the left.
        let beside = |next: Vec2, wide: f32| match next.x >= wide + 12.0 {
            true => next - Vec2::X * (wide + 12.0),
            false => bag + Vec2::X * (w + 12.0),
        };
        let stash = stash.map(|cells| {
            let size = Self::stash_size(cells);
            let at = windows.place(STASH_WINDOW, beside(bag, size.x), size, room);
            (at, cells)
        });
        let next = stash.map_or(bag, |(at, _)| at);
        // Under the store, as many rows as the window has room for.
        let hold = hold.zip(stash).map(|(rows, (at, cells))| {
            let under = at + Vec2::Y * (Self::stash_size(cells).y + 12.0);
            let room_for = (room.y - under.y - Self::hold_size(0).y - 8.0) / HOLD_ROW;
            let rows = rows.min(room_for.floor().max(3.0) as usize);
            let size = Self::hold_size(rows);
            (windows.place(HOLD_WINDOW, under, size, room), rows)
        });
        let case = windows.place(
            CASE_WINDOW,
            beside(next, FIT_W),
            Vec2::new(FIT_W, FIT_TALL),
            room,
        );
        Self {
            left: bag.x,
            top: bag.y,
            case,
            tab,
            stash,
            hold,
        }
    }

    pub(super) fn hold_size(rows: usize) -> Vec2 {
        Vec2::new(
            HOLD_W,
            PAD * 2.0 + TITLE + HOLD_HEAD + HOLD_SEARCH + rows as f32 * HOLD_ROW,
        )
    }

    pub(super) fn hold_panel(&self) -> Option<Rect> {
        let (at, rows) = self.hold?;
        Some(Rect::from_corners(at, at + Self::hold_size(rows)))
    }

    /// The `nth` row of the hold's list.
    pub(super) fn hold_row(&self, nth: usize) -> Option<Rect> {
        let (at, rows) = self.hold?;
        let down = PAD + TITLE + HOLD_HEAD + HOLD_SEARCH + nth as f32 * HOLD_ROW;
        let top = at + Vec2::new(PAD, down);
        (nth < rows)
            .then(|| Rect::from_corners(top, top + Vec2::new(HOLD_W - PAD * 2.0, HOLD_ROW - 4.0)))
    }

    /// The box the hold is searched in, under its count.
    pub(super) fn hold_search(&self) -> Option<Rect> {
        let (at, _) = self.hold?;
        let top = at + Vec2::new(PAD, PAD + TITLE + HOLD_HEAD);
        Some(Rect::from_corners(
            top,
            top + Vec2::new(HOLD_W - PAD * 2.0, HOLD_SEARCH - 6.0),
        ))
    }

    pub(super) fn hold_row_at(&self, at: Vec2) -> Option<usize> {
        let (_, rows) = self.hold?;
        (0..rows).find(|nth| self.hold_row(*nth).is_some_and(|row| row.contains(at)))
    }

    pub(super) fn stash_size((w, h): (u16, u16)) -> Vec2 {
        Vec2::new(
            PAD * 2.0 + w as f32 * CELL,
            PAD * 2.0 + TITLE + h as f32 * CELL + STASH_FOOT,
        )
    }

    pub(super) fn stash_panel(&self) -> Option<Rect> {
        let (at, cells) = self.stash?;
        Some(Rect::from_corners(at, at + Self::stash_size(cells)))
    }

    /// The top-left of an open store's cells.
    pub(super) fn stash_origin(&self) -> Option<Vec2> {
        let (at, _) = self.stash?;
        Some(at + Vec2::new(PAD, PAD + TITLE))
    }

    /// The cell of an open store under a point; fractional, for centring.
    pub(super) fn stash_cell(&self, at: Vec2) -> Option<Vec2> {
        let (_, (w, h)) = self.stash?;
        let local = (at - self.stash_origin()?) / CELL;
        (local.x >= 0.0 && local.y >= 0.0 && local.x < w as f32 && local.y < h as f32)
            .then_some(local)
    }

    pub(super) fn size() -> (f32, f32) {
        let (bw, bh) = crate::items::inventory::BAG;
        (
            PAD * 2.0 + bw as f32 * CELL,
            PAD * 2.0 + TITLE + TABS + bh.max(GEAR_ROWS) as f32 * CELL,
        )
    }

    /// The bag's panel, and the drone's case's beside it.
    pub(super) fn panel(&self) -> Rect {
        let (w, h) = Self::size();
        Rect::new(self.left, self.top, self.left + w, self.top + h)
    }

    pub(super) fn case(&self, frame: &Vehicle) -> Rect {
        let tall = self.fitting_height(frame);
        Rect::from_corners(self.case, self.case + Vec2::new(FIT_W, tall))
    }

    /// The top-left of what a tab shows: the bag's cells, or the gear's.
    pub(super) fn bag(&self) -> Vec2 {
        Vec2::new(self.left + PAD, self.top + PAD + TITLE + TABS)
    }

    pub(super) fn gear(&self) -> Vec2 {
        self.bag()
    }

    /// The tab under a point.
    pub(super) fn tab_at(&self, at: Vec2) -> Option<Tab> {
        let tabs = Tab::ALL.into_iter().enumerate();
        tabs.map(|(nth, tab)| (ui::tab(self.panel(), nth, Tab::ALL.len()), tab))
            .find(|(rect, _)| rect.contains(at))
            .map(|(_, tab)| tab)
    }

    /// The settings' two columns: the story's on the left, the languages on
    /// the right, under the search box.
    pub(super) fn columns(&self) -> [Rect; 2] {
        let (w, _) = Self::size();
        let top = self.bag() + Vec2::new(0.0, SEARCH + 14.0);
        let wide = (w - PAD * 2.0 - COLUMNS_APART) / 2.0;
        [0.0, wide + COLUMNS_APART].map(|x| {
            let at = top + Vec2::new(x, 0.0);
            Rect::from_corners(at, at + Vec2::new(wide, LANGUAGE_TOP))
        })
    }

    /// The settings' rows that answer `search`, and where each lies.
    pub(super) fn settings(&self, words: &I18n, set: &Settings, search: &str) -> Vec<(Row, Rect)> {
        if self.tab != Tab::Settings {
            return Vec::new();
        }
        let (w, _) = Self::size();
        let box_at = self.bag();
        let mut rows = vec![(
            Row::Search,
            Rect::from_corners(box_at, box_at + Vec2::new(w - PAD * 2.0, SEARCH)),
        )];
        let row = |column: Rect, nth: usize| {
            let at = Vec2::new(
                column.min.x,
                column.max.y + nth as f32 * (LANGUAGE_ROW + 6.0),
            );
            Rect::from_corners(at, at + Vec2::new(column.width(), LANGUAGE_ROW))
        };
        let [story, languages] = self.columns();
        let left = LISTED.map(Row::Set);
        let left: Vec<_> = (left.into_iter())
            .filter(|at| at.answers(words, set, search))
            .collect();
        for (nth, at) in left.iter().enumerate() {
            rows.push((at.clone(), row(story, nth)));
        }
        let carried = [Row::Export, Row::Import].map(|at| at.answers(words, set, search));
        if carried.iter().any(|shown| *shown) {
            let whole = row(story, left.len());
            let half = (whole.width() - 6.0) / 2.0;
            for (nth, at) in [Row::Export, Row::Import].into_iter().enumerate() {
                let x = whole.min.x + nth as f32 * (half + 6.0);
                let rect = Rect::new(x, whole.min.y, x + half, whole.max.y);
                rows.push((at, rect));
            }
        }
        let offered = language::offered().iter();
        let offered = offered.map(|(code, _)| Row::Language(code.clone()));
        let offered = offered.filter(|at| at.answers(words, set, search));
        for (nth, at) in offered.enumerate() {
            rows.push((at, row(languages, nth)));
        }
        rows
    }

    /// Each language offered as a row of the settings, all of them shown.
    #[cfg(test)]
    pub(super) fn languages(&self) -> Vec<Rect> {
        let set = Settings::default();
        let rows = self.settings(&language::words("en"), &set, "");
        let rows = rows.into_iter();
        rows.filter(|(row, _)| matches!(row, Row::Language(_)))
            .map(|(_, rect)| rect)
            .collect()
    }

    /// The cell of the bag under a point, if any; fractional, for centring.
    pub(super) fn cell(&self, at: Vec2) -> Option<Vec2> {
        let (bw, bh) = crate::items::inventory::BAG;
        let local = (at - self.bag()) / CELL;
        (self.tab == Tab::Inventory
            && local.x >= 0.0
            && local.y >= 0.0
            && local.x < bw as f32
            && local.y < bh as f32)
            .then_some(local)
    }

    pub(super) fn slot(&self, at: Vec2) -> Option<Slot> {
        let local = (at - self.gear()) / CELL;
        SLOTS
            .iter()
            .filter(|_| self.tab == Tab::Equipment)
            .find(|(_, x, y, w, h)| {
                local.x >= *x as f32
                    && local.y >= *y as f32
                    && local.x < (*x + *w) as f32
                    && local.y < (*y + *h) as f32
            })
            .map(|(slot, ..)| *slot)
    }

    /// The top-left of the drone's fitting, in its case's panel.
    pub(super) fn fitting(&self) -> Vec2 {
        self.case + Vec2::new(PAD, PAD + TITLE)
    }

    pub(super) fn mount(&self, nth: usize) -> Vec2 {
        self.fitting() + Vec2::new(nth as f32 * (CELL + 6.0), FIT_TOP)
    }

    /// Each bay's top-left, one under the other below the mounts.
    pub(super) fn bays(&self, frame: &Vehicle) -> Vec<Vec2> {
        let mut y = FIT_TOP + CELL + FIT_LABEL * 2.0;
        let place = |bay: &Bay| {
            let at = self.fitting() + Vec2::new(0.0, y);
            y += bay.depth as f32 * CELL + FIT_LABEL;
            at
        };
        frame.bays.iter().map(place).collect()
    }

    pub(super) fn fitting_height(&self, frame: &Vehicle) -> f32 {
        let bays = frame.bays.iter();
        let cells: f32 = bays.map(|bay| bay.depth as f32 * CELL + FIT_LABEL).sum();
        PAD * 2.0 + TITLE + FIT_TOP + CELL + FIT_LABEL * 2.0 + cells + FIT_BUTTON + 42.0
    }

    /// The button that recalls the drone or sends it out, under its bays.
    pub(super) fn recall(&self, frame: &Vehicle) -> Rect {
        let corner = Vec2::new(
            self.fitting().x,
            self.case.y + self.fitting_height(frame) - PAD - FIT_BUTTON - 30.0,
        );
        Rect::from_corners(corner, corner + Vec2::new(FIT_W - PAD * 2.0, FIT_BUTTON))
    }

    /// The mount or the bay's cell of the drone's fitting under a point.
    pub(super) fn spot(&self, at: Vec2, frame: &Vehicle) -> Option<At> {
        let within = |corner: Vec2, w: f32, h: f32| {
            let off = at - corner;
            (off.x >= 0.0 && off.y >= 0.0 && off.x < w && off.y < h).then_some(off)
        };
        for (nth, mount) in frame.mounts.iter().enumerate() {
            if within(self.mount(nth), CELL, CELL).is_some() {
                return Some(At::Mount(mount.id.clone()));
            }
        }
        for (bay, corner) in frame.bays.iter().zip(self.bays(frame)) {
            let (w, d) = (bay.width as f32 * CELL, bay.depth as f32 * CELL);
            if let Some(off) = within(corner, w, d) {
                return Some(At::Cell(BayCell {
                    bay: bay.id.clone(),
                    x: (off.x / CELL) as u32,
                    y: (off.y / CELL) as u32,
                }));
            }
        }
        None
    }
}
