//! A spatial inventory: a grid of cells, each item taking a block of them by
//! its footprint, as in Diablo or Resident Evil. Where the slot inventory
//! ([`crate::Inventory`]) asks only how many, this asks where and in what
//! shape: a rifle is long, a helmet square, and what fits is what has room.
//!
//! Pure geometry over any item type: the caller says each item's
//! [`Footprint`] (an itemdb row's `grid`), and the grid keeps where each
//! lies. Every item has an [`ItemId`] that lasts as long as it is in the
//! grid, so a UI or a save holds that rather than a cell.
//!
//! ```
//! use bevy_inventory::grid::{Footprint, Grid};
//!
//! let mut bag: Grid<&str> = Grid::new(10, 4);
//! let rifle = bag.insert("rifle", Footprint::new(4, 1)).unwrap();
//! let helmet = bag.insert("helmet", Footprint::new(2, 2)).unwrap();
//! assert_eq!(bag.at(0, 0), Some(rifle));
//! assert!(bag.get(helmet).is_some());
//! ```

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The cells an item takes upright, and whether it may be turned on its side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Footprint {
    /// Cells across, upright.
    pub width: u16,
    /// Cells down, upright.
    pub height: u16,
    /// Whether it may lie turned a quarter.
    pub rotates: bool,
}

impl Footprint {
    /// A footprint that may be turned; at least a cell each way.
    pub fn new(width: u16, height: u16) -> Self {
        Self {
            width: width.max(1),
            height: height.max(1),
            rotates: true,
        }
    }

    /// One cell.
    pub fn cell() -> Self {
        Self::new(1, 1)
    }

    /// The same, never turned.
    pub fn fixed(self) -> Self {
        Self {
            rotates: false,
            ..self
        }
    }

    /// Cells across and down, lying `turned` or not.
    pub fn size(&self, turned: bool) -> (u16, u16) {
        match turned {
            true => (self.height, self.width),
            false => (self.width, self.height),
        }
    }

    /// The ways it may lie, upright first; a square one has only one.
    pub fn turns(&self) -> &'static [bool] {
        if self.rotates && self.width != self.height {
            &[false, true]
        } else {
            &[false]
        }
    }
}

impl Default for Footprint {
    fn default() -> Self {
        Self::cell()
    }
}

/// An item's handle while it is in a grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ItemId(pub u32);

/// An item where it lies: its top-left cell and whether it is turned.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Placed<T> {
    /// What lies there.
    pub item: T,
    /// Its shape, upright.
    pub footprint: Footprint,
    /// Its top-left cell.
    pub x: u16,
    /// Its top-left cell.
    pub y: u16,
    /// Whether it lies turned a quarter.
    pub turned: bool,
}

impl<T> Placed<T> {
    /// Cells across and down as it lies.
    pub fn size(&self) -> (u16, u16) {
        self.footprint.size(self.turned)
    }

    /// Whether it covers the cell.
    pub fn covers(&self, x: u16, y: u16) -> bool {
        let (w, h) = self.size();
        x >= self.x && y >= self.y && x - self.x < w && y - self.y < h
    }
}

/// Why an item could not be put somewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocked {
    /// It would hang off the grid's edge.
    Outside,
    /// It may not lie turned.
    NoTurn,
    /// Other items are in the way: how many.
    By(usize),
    /// There is no room for it anywhere.
    Full,
}

/// What a drop did.
#[derive(Debug, Clone, PartialEq)]
pub enum Dropped<T> {
    /// It went down on empty cells.
    Placed(ItemId),
    /// It went down on exactly one item, which came up in its place: the
    /// item now held, and its shape.
    Swapped(ItemId, T, Footprint),
}

/// A grid of `width` by `height` cells and what lies in it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(bound(serialize = "T: Serialize", deserialize = "T: Deserialize<'de>"))]
pub struct Grid<T> {
    width: u16,
    height: u16,
    /// Each cell's item, row by row.
    cells: Vec<Option<ItemId>>,
    items: BTreeMap<ItemId, Placed<T>>,
    next: u32,
}

impl<T> Grid<T> {
    /// An empty grid.
    pub fn new(width: u16, height: u16) -> Self {
        Self {
            width,
            height,
            cells: vec![None; width as usize * height as usize],
            items: BTreeMap::new(),
            next: 0,
        }
    }

    /// Cells across.
    pub fn width(&self) -> u16 {
        self.width
    }

    /// Cells down.
    pub fn height(&self) -> u16 {
        self.height
    }

    /// How many items it holds.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether it holds nothing.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// How many cells are free.
    pub fn free(&self) -> usize {
        self.cells.iter().filter(|c| c.is_none()).count()
    }

    fn index(&self, x: u16, y: u16) -> usize {
        y as usize * self.width as usize + x as usize
    }

    /// The item on a cell.
    pub fn at(&self, x: u16, y: u16) -> Option<ItemId> {
        if x >= self.width || y >= self.height {
            return None;
        }
        self.cells[self.index(x, y)]
    }

    /// An item and where it lies.
    pub fn get(&self, id: ItemId) -> Option<&Placed<T>> {
        self.items.get(&id)
    }

    /// An item, to change (its count, its wear); not where it lies.
    pub fn get_mut(&mut self, id: ItemId) -> Option<&mut T> {
        self.items.get_mut(&id).map(|p| &mut p.item)
    }

    /// Every item and where it lies, in the order they were put in.
    pub fn iter(&self) -> impl Iterator<Item = (ItemId, &Placed<T>)> {
        self.items.iter().map(|(id, placed)| (*id, placed))
    }

    /// The items a block of cells overlaps, each once.
    pub fn under(&self, x: u16, y: u16, w: u16, h: u16) -> Vec<ItemId> {
        let mut found = Vec::new();
        for cy in y..y.saturating_add(h).min(self.height) {
            for cx in x..x.saturating_add(w).min(self.width) {
                if let Some(id) = self.cells[self.index(cx, cy)]
                    && !found.contains(&id)
                {
                    found.push(id);
                }
            }
        }
        found
    }

    /// Whether a footprint could lie with its top-left at a cell, the item
    /// `ignoring` (one being moved) counted as not there.
    pub fn check(
        &self,
        footprint: Footprint,
        x: u16,
        y: u16,
        turned: bool,
        ignoring: Option<ItemId>,
    ) -> Result<(), Blocked> {
        if turned && !footprint.rotates {
            return Err(Blocked::NoTurn);
        }
        let (w, h) = footprint.size(turned);
        if w == 0
            || h == 0
            || x as u32 + w as u32 > self.width as u32
            || y as u32 + h as u32 > self.height as u32
        {
            return Err(Blocked::Outside);
        }
        let blocking = self
            .under(x, y, w, h)
            .into_iter()
            .filter(|id| Some(*id) != ignoring)
            .count();
        match blocking {
            0 => Ok(()),
            n => Err(Blocked::By(n)),
        }
    }

    /// Whether a footprint fits there.
    pub fn fits(&self, footprint: Footprint, x: u16, y: u16, turned: bool) -> bool {
        self.check(footprint, x, y, turned, None).is_ok()
    }

    fn mark(&mut self, id: ItemId, x: u16, y: u16, w: u16, h: u16, on: bool) {
        for cy in y..y + h {
            for cx in x..x + w {
                let at = self.index(cx, cy);
                self.cells[at] = on.then_some(id);
            }
        }
    }

    /// Puts an item down with its top-left at a cell.
    pub fn place(
        &mut self,
        item: T,
        footprint: Footprint,
        x: u16,
        y: u16,
        turned: bool,
    ) -> Result<ItemId, (Blocked, T)> {
        if let Err(why) = self.check(footprint, x, y, turned, None) {
            return Err((why, item));
        }
        let id = ItemId(self.next);
        self.next += 1;
        let (w, h) = footprint.size(turned);
        self.mark(id, x, y, w, h, true);
        self.items.insert(
            id,
            Placed {
                item,
                footprint,
                x,
                y,
                turned,
            },
        );
        Ok(id)
    }

    /// The first place a footprint fits, as Diablo fills a bag: down each
    /// column from the left, upright before turned.
    pub fn room_for(&self, footprint: Footprint) -> Option<(u16, u16, bool)> {
        for &turned in footprint.turns() {
            let (w, h) = footprint.size(turned);
            if w > self.width || h > self.height {
                continue;
            }
            for x in 0..=self.width - w {
                for y in 0..=self.height - h {
                    if self.fits(footprint, x, y, turned) {
                        return Some((x, y, turned));
                    }
                }
            }
        }
        None
    }

    /// Puts an item wherever it first fits.
    pub fn insert(&mut self, item: T, footprint: Footprint) -> Result<ItemId, (Blocked, T)> {
        match self.room_for(footprint) {
            Some((x, y, turned)) => self.place(item, footprint, x, y, turned),
            None => Err((Blocked::Full, item)),
        }
    }

    /// Takes an item out.
    pub fn take(&mut self, id: ItemId) -> Option<(T, Footprint)> {
        let placed = self.items.remove(&id)?;
        let (w, h) = placed.size();
        self.mark(id, placed.x, placed.y, w, h, false);
        Some((placed.item, placed.footprint))
    }

    /// Moves an item, keeping its id: to another cell, turned or not.
    pub fn move_to(&mut self, id: ItemId, x: u16, y: u16, turned: bool) -> Result<(), Blocked> {
        let footprint = self.items.get(&id).ok_or(Blocked::Outside)?.footprint;
        self.check(footprint, x, y, turned, Some(id))?;
        let placed = self.items.get_mut(&id).expect("checked above");
        let (w, h) = placed.size();
        let (ox, oy) = (placed.x, placed.y);
        (placed.x, placed.y, placed.turned) = (x, y, turned);
        self.mark(id, ox, oy, w, h, false);
        let (w, h) = footprint.size(turned);
        self.mark(id, x, y, w, h, true);
        Ok(())
    }

    /// Drops a held item with its top-left at a cell, as a cursor does: onto
    /// empty cells it is placed; onto exactly one item, that one comes up
    /// into the hand in its place; onto more, or off the edge, it stays held.
    pub fn drop_at(
        &mut self,
        item: T,
        footprint: Footprint,
        x: u16,
        y: u16,
        turned: bool,
    ) -> Result<Dropped<T>, (Blocked, T)> {
        match self.check(footprint, x, y, turned, None) {
            Ok(()) => self
                .place(item, footprint, x, y, turned)
                .map(Dropped::Placed),
            Err(Blocked::By(1)) => {
                let (w, h) = footprint.size(turned);
                let under = self.under(x, y, w, h)[0];
                let (up, up_footprint) = self.take(under).expect("an item under it");
                let id = match self.place(item, footprint, x, y, turned) {
                    Ok(id) => id,
                    Err(_) => unreachable!("the only item in the way was taken up"),
                };
                Ok(Dropped::Swapped(id, up, up_footprint))
            }
            Err(why) => Err((why, item)),
        }
    }

    /// Lays everything out again, largest first, each where it first fits:
    /// the bag tidied, its free cells gathered to the right. Items keep their
    /// ids. Whatever does not fit again (it cannot, if it all fit before
    /// and nothing grew) is handed back.
    pub fn tidy(&mut self) -> Vec<(T, Footprint)> {
        let mut all: Vec<(ItemId, Placed<T>)> =
            std::mem::take(&mut self.items).into_iter().collect();
        self.cells.iter_mut().for_each(|c| *c = None);
        all.sort_by_key(|(id, p)| {
            (
                std::cmp::Reverse(p.footprint.width as u32 * p.footprint.height as u32),
                std::cmp::Reverse(p.footprint.width.max(p.footprint.height)),
                *id,
            )
        });
        let mut left = Vec::new();
        for (id, mut placed) in all {
            match self.room_for(placed.footprint) {
                Some((x, y, turned)) => {
                    (placed.x, placed.y, placed.turned) = (x, y, turned);
                    let (w, h) = placed.size();
                    self.mark(id, x, y, w, h, true);
                    self.items.insert(id, placed);
                }
                None => left.push((placed.item, placed.footprint)),
            }
        }
        left
    }

    /// The first item for which `pred` holds.
    pub fn find(&self, mut pred: impl FnMut(&T) -> bool) -> Option<ItemId> {
        self.items
            .iter()
            .find(|(_, p)| pred(&p.item))
            .map(|(id, _)| *id)
    }

    /// Whether the cells agree with the items: each item's cells are its
    /// own and no cell names an item that is not there. For tests and for
    /// checking a save as it is read.
    pub fn sound(&self) -> bool {
        if self.cells.len() != usize::from(self.width) * usize::from(self.height) {
            return false;
        }
        let mut counted = 0;
        for (id, placed) in &self.items {
            let (w, h) = placed.size();
            if id.0 >= self.next
                || w == 0
                || h == 0
                || (placed.turned && !placed.footprint.rotates)
                || u32::from(placed.x) + u32::from(w) > u32::from(self.width)
                || u32::from(placed.y) + u32::from(h) > u32::from(self.height)
            {
                return false;
            }
            for cy in placed.y..placed.y + h {
                for cx in placed.x..placed.x + w {
                    if self.cells[self.index(cx, cy)] != Some(*id) {
                        return false;
                    }
                    counted += 1;
                }
            }
        }
        counted == self.cells.iter().filter(|c| c.is_some()).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_queries_clip_and_inconsistent_saves_fail_validation() {
        let mut bag = Grid::new(2, 1);
        let id = bag.place(7, Footprint::cell(), 1, 0, false).unwrap();
        assert_eq!(bag.under(1, 0, u16::MAX, 1), vec![id]);
        assert!(bag.under(u16::MAX, 0, 2, 1).is_empty());
        assert!(bag.sound());
        bag.items.get_mut(&id).unwrap().x = u16::MAX;
        assert!(!bag.sound());
        bag.items.get_mut(&id).unwrap().x = 1;
        bag.cells.pop();
        assert!(!bag.sound());
    }

    #[test]
    fn items_fill_down_each_column_from_the_left() {
        let mut bag: Grid<u32> = Grid::new(4, 3);
        let a = bag.insert(1, Footprint::new(1, 2)).unwrap();
        let b = bag.insert(2, Footprint::cell()).unwrap();
        let c = bag.insert(3, Footprint::cell()).unwrap();
        assert_eq!((bag.get(a).unwrap().x, bag.get(a).unwrap().y), (0, 0));
        assert_eq!((bag.get(b).unwrap().x, bag.get(b).unwrap().y), (0, 2));
        assert_eq!((bag.get(c).unwrap().x, bag.get(c).unwrap().y), (1, 0));
        assert!(bag.sound());
    }

    #[test]
    fn a_long_thing_is_turned_when_it_only_fits_on_its_side() {
        let mut bag: Grid<&str> = Grid::new(2, 4);
        let id = bag.insert("rifle", Footprint::new(4, 1)).unwrap();
        assert!(bag.get(id).unwrap().turned);
        assert_eq!(bag.get(id).unwrap().size(), (1, 4));
        let mut tight: Grid<&str> = Grid::new(2, 4);
        let (why, _) = tight
            .insert("rifle", Footprint::new(4, 1).fixed())
            .unwrap_err();
        assert_eq!(why, Blocked::Full);
    }

    #[test]
    fn nothing_overlaps_or_hangs_off_the_edge() {
        let mut bag: Grid<u8> = Grid::new(3, 3);
        bag.place(0, Footprint::new(2, 2), 0, 0, false).unwrap();
        assert_eq!(
            bag.check(Footprint::cell(), 1, 1, false, None),
            Err(Blocked::By(1))
        );
        assert_eq!(
            bag.check(Footprint::new(2, 1), 2, 2, false, None),
            Err(Blocked::Outside)
        );
        assert!(bag.fits(Footprint::new(1, 3), 2, 0, false));
        assert_eq!(bag.free(), 5);
    }

    #[test]
    fn dropping_onto_one_item_picks_it_up_and_onto_two_does_nothing() {
        let mut bag: Grid<&str> = Grid::new(4, 2);
        bag.place("a", Footprint::cell(), 0, 0, false).unwrap();
        bag.place("b", Footprint::cell(), 1, 0, false).unwrap();
        match bag.drop_at("helmet", Footprint::new(2, 2), 1, 0, false) {
            Ok(Dropped::Swapped(_, up, _)) => assert_eq!(up, "b"),
            other => panic!("{other:?}"),
        }
        // Now the helmet covers (1..3, 0..2) and "a" is at (0, 0): a 2x1 held
        // over both is blocked by two and stays in the hand.
        let (why, held) = bag
            .drop_at("rifle", Footprint::new(2, 1), 0, 0, false)
            .unwrap_err();
        assert_eq!((why, held), (Blocked::By(2), "rifle"));
        assert!(bag.sound());
    }

    #[test]
    fn a_moved_item_keeps_its_id_and_may_overlap_where_it_was() {
        let mut bag: Grid<u8> = Grid::new(3, 3);
        let id = bag.place(7, Footprint::new(2, 1), 0, 0, false).unwrap();
        bag.move_to(id, 1, 0, false).unwrap();
        assert_eq!(bag.at(0, 0), None);
        assert_eq!(bag.at(2, 0), Some(id));
        bag.move_to(id, 1, 0, true).unwrap();
        assert_eq!(bag.at(1, 1), Some(id));
        assert!(bag.sound());
    }

    #[test]
    fn tidying_packs_the_largest_first_and_keeps_every_item() {
        let mut bag: Grid<u32> = Grid::new(4, 4);
        let mut ids = Vec::new();
        for (i, (w, h)) in [(1, 1), (2, 2), (1, 1), (1, 3), (2, 1)]
            .into_iter()
            .enumerate()
        {
            ids.push(bag.insert(i as u32, Footprint::new(w, h)).unwrap());
        }
        let small = ids[0];
        bag.take(ids[2]);
        let left = bag.tidy();
        assert!(left.is_empty());
        assert_eq!(bag.len(), 4);
        assert!(bag.get(small).is_some(), "ids survive a tidy");
        // The 2x2 is first, top-left.
        assert_eq!(bag.at(0, 0), Some(ids[1]));
        assert!(bag.sound());
    }

    #[test]
    #[cfg(feature = "snapshot")]
    fn a_grid_survives_a_save() {
        let mut bag: Grid<String> = Grid::new(5, 2);
        bag.insert("medkit".into(), Footprint::new(2, 1)).unwrap();
        let text = serde_json::to_string(&bag).unwrap();
        let back: Grid<String> = serde_json::from_str(&text).unwrap();
        assert!(back.sound());
        assert_eq!(back.len(), 1);
    }
}
