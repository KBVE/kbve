//! Trades between two players, from the asking until both agree to one table.

use std::collections::BTreeMap;

use kbve_proto::kbve::chuckrpg::v1::{
    ZoneLoose, ZoneTable, ZoneTableStands, ZoneTrade, ZoneTradeDoes,
};
use psx_sim::PlayerId;

use crate::heaps::Key;
use crate::heaps::Loose;
use crate::live::{Plays, Struck, ended};
use crate::saves::drawn;
use crate::sheet::piles;

/// How long one who is asked has to say yes.
const ASKED_MS: i64 = 20_000;
/// How long one waits before they ask the same one again after nothing came of it, twice as long each time.
const PAUSE_MS: i64 = 5_000;
const LONGEST_MS: i64 = 300_000;
/// And after how long without asking that begins anew.
const FORGETS_MS: i64 = 600_000;
/// The least time between two tables that the same two are told of.
const TELLS_MS: u64 = 200;

/// Those whose characters the zone keeps.
pub type Players<'a> = BTreeMap<PlayerId, &'a mut Plays>;

struct Side {
    player: PlayerId,
    offer: Vec<Loose>,
    agreed: bool,
}

struct Trade {
    /// Whoever asked comes first.
    sides: [Side; 2],
    /// Until when it is only asked for.
    until_ms: Option<i64>,
    table: u32,
    /// Why it did not change hands when both had last agreed.
    bars: Option<ZoneTableStands>,
    /// Whether both are still to be told how it is.
    news: bool,
    told_ms: Option<i64>,
    /// Who asked whom.
    who: [Key; 2],
}

/// Until when one is not to ask another again.
struct Pause {
    until_ms: i64,
    times: u32,
}

impl Trade {
    fn is(&self, side: usize) -> ZoneTable {
        let (mine, theirs) = (&self.sides[side], &self.sides[1 - side]);
        let stands = match self.until_ms {
            Some(_) => ZoneTableStands::Asked,
            None => self.bars.unwrap_or(ZoneTableStands::Open),
        };
        let wired = |offer: &[Loose]| -> Vec<ZoneLoose> {
            (1..).zip(offer).map(|(n, l)| l.wire(n)).collect()
        };
        ZoneTable {
            stands: stands.into(),
            player: theirs.player,
            table: self.table,
            mine: wired(&mine.offer),
            theirs: wired(&theirs.offer),
            agreed: mine.agreed,
            they_agreed: theirs.agreed,
        }
    }

    /// It is another table, to which nobody has agreed.
    fn changes(&mut self, last: &mut u32) {
        *last = last.wrapping_add(1).max(1);
        self.table = *last;
        self.unagrees();
        self.bars = None;
    }

    fn barred(&mut self, why: ZoneTableStands) {
        self.bars = Some(why);
        self.unagrees();
    }

    fn unagrees(&mut self) {
        self.sides.iter_mut().for_each(|s| s.agreed = false);
        self.news = true;
    }
}

pub struct Trades {
    all: Vec<Trade>,
    /// The last table there was: no two trades have one of the same number, so a late yes to one is none to another.
    last: u32,
    pauses: BTreeMap<[Key; 2], Pause>,
}

impl Default for Trades {
    /// Begins anywhere, as sheets have the numbers of what was traded before the zone began.
    fn default() -> Self {
        Self {
            all: Vec::new(),
            last: drawn() as u32,
            pauses: BTreeMap::new(),
        }
    }
}

impl Trades {
    pub fn idle(&self) -> bool {
        self.all.is_empty()
    }

    /// Nothing came of it: tells both, and has who asked wait before they do so again if there was no yes.
    fn ends(&mut self, trade: Trade, players: &mut Players, now_ms: i64) {
        for side in 0..2 {
            if let Some(plays) = players.get_mut(&trade.sides[side].player) {
                plays.tables(ended(trade.sides[1 - side].player));
            }
        }
        if trade.until_ms.is_none() {
            return;
        }
        let old = |p: &Pause| now_ms.saturating_sub(p.until_ms) >= FORGETS_MS;
        self.pauses.retain(|_, p| !old(p));
        let first = Pause {
            until_ms: 0,
            times: 0,
        };
        let pause = self.pauses.entry(trade.who).or_insert(first);
        let long = (PAUSE_MS << pause.times.min(10)).min(LONGEST_MS);
        pause.until_ms = now_ms.saturating_add(long);
        pause.times += 1;
    }

    /// Whether one may ask another now.
    fn may(&self, by: PlayerId, whom: PlayerId, players: &Players, now_ms: i64) -> bool {
        let (Some(one), Some(other)) = (players.get(&by), players.get(&whom)) else {
            return false;
        };
        let who = [one.key().clone(), other.key().clone()];
        let waits = self.pauses.get(&who).is_some_and(|p| now_ms < p.until_ms);
        by != whom && !waits && one.trades() && other.trades() && self.find(whom).is_none()
    }

    /// Which trade a player is in, and on which side.
    fn find(&self, id: PlayerId) -> Option<(usize, usize)> {
        let sides =
            |(i, t): (usize, &Trade)| Some((i, t.sides.iter().position(|s| s.player == id)?));
        self.all.iter().enumerate().find_map(sides)
    }

    pub fn hears(
        &mut self,
        by: PlayerId,
        said: &ZoneTrade,
        players: &mut Players,
        beside: impl Fn(PlayerId, PlayerId) -> bool,
        now_ms: i64,
    ) {
        let whom = said.player;
        let found = self.find(by);
        // One who is only asked may ask someone else, and that is a no.
        let asked = |&(at, side): &(usize, usize)| {
            let trade = &self.all[at];
            side == 1 && trade.until_ms.is_some() && trade.sides[0].player != whom
        };
        if said.does() == ZoneTradeDoes::Ask && found.as_ref().is_none_or(asked) {
            if self.may(by, whom, players, now_ms) && beside(by, whom) {
                if let Some((at, _)) = found {
                    let refused = self.all.swap_remove(at);
                    self.ends(refused, players, now_ms);
                }
                self.all.push(Trade {
                    who: [by, whom].map(|id| players[&id].key().clone()),
                    told_ms: None,
                    sides: [by, whom].map(|player| Side {
                        player,
                        offer: Vec::new(),
                        agreed: false,
                    }),
                    until_ms: Some(now_ms.saturating_add(ASKED_MS)),
                    table: 0,
                    bars: None,
                    news: true,
                });
            } else if let Some(plays) = players.get_mut(&by) {
                plays.tables(ended(whom));
                if let Some((at, _)) = found {
                    self.all[at].news = true;
                }
            }
            return;
        }
        let Some((at, side)) = found else {
            return;
        };
        let trade = &mut self.all[at];
        let open = trade.until_ms.is_none();
        match said.does() {
            // Two who ask each other have both said yes.
            ZoneTradeDoes::Ask | ZoneTradeDoes::Accept => {
                if !open && side == 1 && trade.sides[0].player == whom {
                    trade.until_ms = None;
                    trade.changes(&mut self.last);
                }
            }
            ZoneTradeDoes::Offer if open => {
                let few = said.items.len() <= piles();
                // No page sets those two, and they would be kept with the trade.
                let plain = |l: Loose| Loose {
                    tier: 0,
                    of: None,
                    ..l
                };
                let read = said.items.iter().map(|l| Loose::read(l).map(plain));
                let read: Option<Vec<_>> = few.then(|| read.collect()).flatten();
                // One that could not be leaves what was offered, but not that anyone agreed to it.
                let Some(mut offer) = read else {
                    return trade.changes(&mut self.last);
                };
                let cut = players.get(&by).is_none_or(|p| p.cuts(&mut offer));
                if offer != trade.sides[side].offer {
                    trade.sides[side].offer = offer;
                    trade.changes(&mut self.last);
                }
                trade.news |= cut;
            }
            ZoneTradeDoes::Agree if open && said.table == trade.table => {
                trade.sides[side].agreed = true;
                (trade.bars, trade.news) = (None, true);
            }
            ZoneTradeDoes::Leave => {
                let left = self.all.swap_remove(at);
                self.ends(left, players, now_ms);
            }
            _ => {}
        }
    }

    /// Ends those that cannot go on, tells of what has changed, and has what both agreed to change hands.
    pub fn tends(
        &mut self,
        players: &mut Players,
        beside: impl Fn(PlayerId, PlayerId) -> bool,
        now_ms: i64,
    ) {
        for mut trade in std::mem::take(&mut self.all) {
            let ids = trade.sides.each_ref().map(|s| s.player);
            let there = ids
                .iter()
                .all(|id| players.get(id).is_some_and(|p| p.trades()));
            let late = trade.until_ms.is_some_and(|until| now_ms >= until);
            if late || !there || !beside(ids[0], ids[1]) {
                self.ends(trade, players, now_ms);
                continue;
            }
            let mut cut = false;
            for side in &mut trade.sides {
                cut |= players[&side.player].cuts(&mut side.offer);
            }
            if cut {
                trade.changes(&mut self.last);
            }
            let soon = |told: i64| now_ms.abs_diff(told) < TELLS_MS;
            if trade.news && !trade.told_ms.is_some_and(soon) {
                (trade.news, trade.told_ms) = (false, Some(now_ms));
                trade.tells(players);
            }
            if trade.sides.iter().all(|s| s.agreed) {
                match trade.strikes(players) {
                    Struck::Done => {
                        if trade.news {
                            trade.tells(players);
                        }
                        self.pauses.remove(&trade.who);
                        continue;
                    }
                    Struck::Later => {}
                    Struck::NoRoom => trade.barred(ZoneTableStands::NoRoom),
                    Struck::TooNew => trade.barred(ZoneTableStands::TooNew),
                    Struck::Unsettled => trade.barred(ZoneTableStands::Unsettled),
                    Struck::Known => trade.changes(&mut self.last),
                    Struck::Over => {
                        self.ends(trade, players, now_ms);
                        continue;
                    }
                }
            }
            self.all.push(trade);
        }
    }
}

impl Trade {
    fn tells(&self, players: &mut Players) {
        for side in 0..2 {
            if let Some(plays) = players.get_mut(&self.sides[side].player) {
                plays.tables(self.is(side));
            }
        }
    }

    fn strikes(&self, players: &mut Players) -> Struck {
        let [one, other] = self.sides.each_ref().map(|s| players.remove(&s.player));
        let (Some(one), Some(other)) = (one, other) else {
            return Struck::Over;
        };
        let deals = [0, 1].map(|side| ZoneTable {
            stands: ZoneTableStands::Done.into(),
            ..self.is(side)
        });
        let gives = self.sides.each_ref().map(|s| &s.offer[..]);
        let struck = Plays::swaps([&mut *one, &mut *other], gives, deals);
        players.insert(self.sides[0].player, one);
        players.insert(self.sides[1].player, other);
        struck
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::Duration;

    use bytes::Bytes;
    use kbve_proto::kbve::chuckrpg::v1::{
        ZoneDeal, ZoneDeed, ZoneDeedKind, ZoneServerMessage, ZoneSheet, ZoneSourceKind,
    };
    use prost::Message as _;
    use rusqlite::Connection;
    use tokio::sync::mpsc;

    use super::*;
    use crate::live::tests::{chests, drops, live, takes};
    use crate::live::{Afoot, Live, OWNS, Tally};
    use crate::saves::{Does as Puts, Said, Saves};
    use crate::sheet::{Deal, Place, Sheet};
    use crate::sources;
    use ZoneTableStands::{Asked, Done, Ended, NoRoom, Open, TooNew, Unsettled};
    use ZoneTradeDoes::{Accept, Agree, Ask, Leave, Offer};

    const NAMES: [&str; 2] = ["ann", "bob"];
    const NOW: i64 = 1_000;
    const HERE: [f32; 3] = [0.0; 3];

    type Moved = Vec<(String, i64)>;

    /// Two who stand beside each other, both with a save and older than a day.
    struct Two {
        path: PathBuf,
        saves: Saves,
        live: Arc<Live>,
        trades: Trades,
        plays: [Option<Plays>; 2],
        own: [mpsc::Receiver<Bytes>; 2],
        beside: bool,
        now: i64,
        /// How long a tick takes, so that both are told in each if there is anything.
        tick: i64,
        told: [Vec<ZoneTable>; 2],
        sheets: [Option<ZoneSheet>; 2],
        /// What each had at first.
        was: [BTreeMap<String, u32>; 2],
        /// What came into the world or went out of it since.
        by: BTreeMap<String, i64>,
    }

    fn some(item: &str, count: u32) -> Loose {
        Loose {
            item: item.into(),
            count,
            ..Loose::default()
        }
    }

    fn sword() -> Loose {
        Loose {
            wear: 9,
            sigil: Some("sigil-of-the-edge".into()),
            ..some("iron-sword", 1)
        }
    }

    fn moved(all: &[(&str, i64)]) -> Moved {
        all.iter().map(|&(item, n)| (item.into(), n)).collect()
    }

    fn uses(seq: u32, item: &str, count: i32) -> ZoneDeed {
        let mut deed = takes(seq, None, 1);
        deed.kind = ZoneDeedKind::Used.into();
        deed.changes[0].r#ref = item.into();
        deed.changes[0].by = -count;
        deed
    }

    async fn joins(live: &Arc<Live>, name: &str, page: u32) -> (Plays, mpsc::Receiver<Bytes>) {
        let held = live.take(name, 0, page).await.unwrap();
        let (tells, own) = mpsc::channel(OWNS);
        (Plays::new(held, page, tells), own)
    }

    impl Two {
        async fn new(name: &str) -> Self {
            Self::with(name, &[]).await
        }

        /// Of whom the first has this as well.
        async fn with(name: &str, more: &[(&str, u32)]) -> Self {
            let (path, saves, live) = live(&format!("trade-{name}"));
            for name in NAMES {
                saves.put(name, 0, 0, Puts::Save("{}")).unwrap();
            }
            let (ann, hers) = joins(&live, "ann", 1).await;
            let (bob, his) = joins(&live, "bob", 2).await;
            ann.ages(25);
            bob.ages(25);
            more.iter().for_each(|(item, n)| ann.sets(item, *n));
            live.write().await.unwrap();
            let was = [&ann, &bob].map(|p| p.sheet().have);
            let mut two = Self {
                path,
                saves,
                live,
                trades: Trades {
                    last: 0,
                    ..Trades::default()
                },
                plays: [Some(ann), Some(bob)],
                own: [hers, his],
                beside: true,
                now: NOW,
                tick: TELLS_MS as i64,
                told: Default::default(),
                sheets: Default::default(),
                was,
                by: BTreeMap::new(),
            };
            two.ticks();
            two
        }

        fn all<T>(&mut self, does: impl FnOnce(&mut Trades, &mut Players, bool, i64) -> T) -> T {
            let players = (1..).zip(&mut self.plays);
            let mut players = players
                .filter_map(|(id, p)| Some((id, p.as_mut()?)))
                .collect();
            does(&mut self.trades, &mut players, self.beside, self.now)
        }

        fn says(&mut self, side: usize, does: ZoneTradeDoes, offer: &[Loose], table: u32) {
            let said = ZoneTrade {
                does: does.into(),
                player: 2 - side as u32,
                items: (1..).zip(offer).map(|(n, l)| l.wire(n)).collect(),
                table,
            };
            self.said(side, &said);
        }

        fn said(&mut self, side: usize, said: &ZoneTrade) {
            let by = side as u32 + 1;
            self.all(|trades, players, beside, now| {
                trades.hears(by, said, players, |_, _| beside, now);
            });
        }

        /// One tick of the zone, and all that is told in it.
        fn ticks(&mut self) {
            self.all(|trades, players, beside, now| trades.tends(players, |_, _| beside, now));
            self.now += self.tick;
            for side in 0..2 {
                if let Some(plays) = &mut self.plays[side] {
                    plays.answer();
                }
                while let Ok(frame) = self.own[side].try_recv() {
                    use kbve_proto::kbve::chuckrpg::v1::zone_server_message::Message;
                    match ZoneServerMessage::decode(frame).unwrap().message {
                        Some(Message::Table(table)) => {
                            self.told[side].push(table);
                            self.sheets[side] = None;
                        }
                        Some(Message::Own(own)) => {
                            self.sheets[side] = own.sheet.or(self.sheets[side].take());
                        }
                        other => panic!("{other:?}"),
                    }
                }
            }
        }

        fn stands(&self) -> [ZoneTableStands; 2] {
            self.told.each_ref().map(|t| t.last().unwrap().stands())
        }

        fn table(&self) -> u32 {
            let [hers, his] = self.told.each_ref().map(|t| t.last().unwrap().table);
            assert_eq!(hers, his);
            hers
        }

        fn agreed(&self) -> [bool; 2] {
            let [hers, his] = self.told.each_ref().map(|t| t.last().unwrap());
            assert_eq!(
                (hers.agreed, hers.they_agreed),
                (his.they_agreed, his.agreed)
            );
            [hers.agreed, his.agreed]
        }

        fn opens(&mut self) {
            self.now += LONGEST_MS;
            self.says(0, Ask, &[], 0);
            self.ticks();
            assert_eq!(self.stands(), [Asked; 2]);
            self.says(1, Accept, &[], 0);
            self.ticks();
            assert_eq!(self.stands(), [Open; 2]);
        }

        fn offers(&mut self, hers: &[Loose], his: &[Loose]) {
            self.says(0, Offer, hers, 0);
            self.says(1, Offer, his, 0);
            self.ticks();
        }

        fn agrees(&mut self) {
            let table = self.table();
            self.says(0, Agree, &[], table);
            self.says(1, Agree, &[], table);
            self.ticks();
        }

        /// Both have agreed, and it has changed hands in memory.
        fn swaps(&mut self, hers: &[Loose], his: &[Loose]) {
            self.opens();
            self.offers(hers, his);
            self.agrees();
            assert_eq!(self.agreed(), [true; 2]);
            assert!(self.trades.idle());
        }

        fn since(&self, now: [Sheet; 2]) -> [Moved; 2] {
            let sum = |all: &[BTreeMap<String, u32>; 2]| {
                let mut sum: BTreeMap<String, i64> = BTreeMap::new();
                for (item, n) in all.iter().flatten() {
                    *sum.entry(item.clone()).or_default() += i64::from(*n);
                }
                sum
            };
            let now = now.map(|s| s.have);
            let mut due = sum(&self.was);
            for (item, by) in &self.by {
                *due.entry(item.clone()).or_default() += by;
            }
            due.retain(|_, n| *n != 0);
            assert_eq!(sum(&now), due, "something is there twice, or gone");
            [0, 1].map(|side| {
                let of = |all: &BTreeMap<String, u32>, item: &String| {
                    i64::from(all.get(item).copied().unwrap_or(0))
                };
                let mut each: Moved = (due.keys())
                    .map(|i| (i.clone(), of(&now[side], i) - of(&self.was[side], i)))
                    .collect();
                each.retain(|(_, n)| *n != 0);
                each
            })
        }

        /// What each has more or less of than at first, in memory.
        fn has(&self) -> [Moved; 2] {
            self.since(self.plays.each_ref().map(|p| p.as_ref().unwrap().sheet()))
        }

        /// The same in the file, as the next zone reads it.
        fn kept(&self) -> [Moved; 2] {
            let file = Saves::open(&self.path).unwrap();
            self.since(NAMES.map(|name| file.all(name).unwrap().remove(0).sheet.unwrap()))
        }

        async fn writes(&mut self) {
            self.live.write().await.unwrap();
            self.ticks();
        }

        fn plays(&mut self, side: usize) -> &mut Plays {
            self.plays[side].as_mut().unwrap()
        }

        fn ends(self) {
            std::fs::remove_file(&self.path).unwrap();
        }
    }

    const NOTHING: [Moved; 2] = [Vec::new(), Vec::new()];

    /// She gives a hundred coins and a sword for five arrows.
    fn hers() -> [Loose; 2] {
        [some("coin", 100), sword()]
    }

    fn his() -> [Loose; 1] {
        [some("arrow", 5)]
    }

    fn swapped() -> [Moved; 2] {
        [
            moved(&[("arrow", 5), ("coin", -100), ("iron-sword", -1)]),
            moved(&[("arrow", -5), ("coin", 100), ("iron-sword", 1)]),
        ]
    }

    #[tokio::test]
    async fn what_two_agree_to_changes_hands_and_they_hear_so_once_it_is_on_the_disk() {
        let mut two = Two::with("plain", &[("old-polaroid", 1)]).await;
        let print = Loose {
            print: Some(3),
            ..some("old-polaroid", 1)
        };
        let [coins, sword] = hers();
        two.swaps(&[coins, sword.clone(), print.clone()], &his());
        for _ in 0..20 {
            two.ticks();
        }
        assert_eq!(two.kept(), NOTHING);
        assert_eq!(two.stands(), [Open; 2], "it may still not be so");
        assert!(!two.plays(0).trades(), "one at a time");
        two.writes().await;
        assert_eq!(two.stands(), [Done; 2]);
        let mut due = swapped();
        due[0].push(("old-polaroid".into(), -1));
        due[1].push(("old-polaroid".into(), 1));
        assert_eq!((two.has(), two.kept()), (due.clone(), due));
        let deal = two.told[1].last().unwrap();
        assert_eq!(deal.player, 1);
        assert_eq!(deal.theirs[1..], [sword.wire(2), print.wire(3)]);
        // With it goes all they have, and how what came to them is.
        let sheets = two.sheets.each_ref().map(|s| s.as_ref().unwrap());
        assert!(sheets.iter().all(|s| s.taken.is_empty()));
        let hers = vec![some("coin", 100).wire(1), sword.wire(2), print.wire(3)];
        let his = vec![some("arrow", 5).wire(1)];
        let table = deal.table;
        let deals = [(hers.clone(), his.clone()), (his, hers)];
        let deals = deals.map(|(gave, got)| [ZoneDeal { table, gave, got }]);
        assert_eq!(
            sheets.map(|s| &s.deals[..]),
            deals.each_ref().map(|d| &d[..])
        );
        // And so a page has it that comes back later, from the file.
        for (name, deals) in NAMES.iter().zip(&deals) {
            let kept = two.saves.all(name).unwrap().remove(0).sheet.unwrap();
            assert_eq!(kept.wire().deals, deals);
        }
        assert!(
            sheets[1]
                .have
                .iter()
                .any(|h| (h.r#ref.as_str(), h.count) == ("coin", 350))
        );
        let told = two.told.each_ref().map(Vec::len);
        two.writes().await;
        assert_eq!(two.told.each_ref().map(Vec::len), told);
        assert!(two.plays(0).trades() && two.plays(1).trades());
        two.ends();
    }

    #[tokio::test]
    async fn a_trade_is_open_until_a_save_has_settled_it_and_again_if_the_next_has_not() {
        let mut two = Two::new("untold").await;
        let bob = ("bob".to_owned(), 0);
        two.swaps(&hers(), &his());
        let table = two.table();
        two.writes().await;
        // A page that never heard of it goes on and saves, over and over.
        for seq in 1..=20 {
            assert_eq!(two.plays(1).does(vec![takes(seq, None, 1)]), 0);
            let settled = ["", ",\"settled\":[]", ",\"settled\":[4000000000]"][seq as usize % 3];
            let save = format!("{{\"told\":[2,{seq}]{settled}}}");
            let at = two.saves.revision("bob", 0).unwrap();
            two.saves.put("bob", 0, at, Puts::Save(&save)).unwrap();
            two.live.saved(&bob, Said::of(&save));
            assert_eq!(two.plays(1).sheet().deals.len(), 1);
        }
        two.by.insert("coin".into(), 20);
        two.writes().await;
        // It is there for whoever loads it, here or in the next zone.
        let kept = |two: &Two| {
            let kept = two.saves.all("bob").unwrap().remove(0).sheet.unwrap();
            let next = Saves::open(&two.path).unwrap();
            let loaded = next.load("bob", 0, "next", 3).unwrap().sheet;
            assert_eq!(kept.deals, loaded.deals);
            let of = |d: &Deal| (d.table, d.settled);
            assert_eq!(two.plays[1].as_ref().unwrap().sheet().deals, kept.deals);
            assert_eq!(kept.wire().deals.len(), kept.deals.len());
            kept.deals.iter().map(of).collect::<Vec<_>>()
        };
        assert_eq!(kept(&two), [(table, false)]);
        // One page settles it. Then comes the save of another, which was away since before the trade.
        for (save, settled) in [
            (format!("{{\"settled\":[7,{table}]}}"), true),
            ("{\"settled\":[7]}".into(), false),
            (format!("{{\"settled\":[{table}]}}"), true),
            ("{}".into(), false),
        ] {
            let at = two.saves.revision("bob", 0).unwrap();
            two.saves.put("bob", 0, at, Puts::Save(&save)).unwrap();
            two.live.saved(&bob, Said::of(&save));
            assert_eq!(kept(&two), [(table, settled)], "{save}");
        }
        two.ends();
    }

    #[tokio::test]
    async fn a_trade_goes_with_a_character_that_is_erased() {
        let mut two = Two::new("gone").await;
        two.swaps(&hers(), &his());
        two.writes().await;
        two.saves.put("bob", 0, 1, Puts::Empty).unwrap();
        two.saves.put("bob", 0, 2, Puts::Save("{}")).unwrap();
        let kept = two.saves.all("bob").unwrap().remove(0).sheet.unwrap();
        assert!(kept.deals.is_empty());
        let loaded = two.saves.load("bob", 0, "next", 3).unwrap();
        assert!(loaded.sheet.deals.is_empty());
        two.ends();
    }

    #[tokio::test]
    async fn a_yes_is_to_one_table_and_none_to_what_it_becomes() {
        let mut two = Two::new("table").await;
        two.opens();
        two.offers(&hers(), &his());
        let table = two.table();
        two.says(0, Agree, &[], table);
        two.ticks();
        assert_eq!(two.agreed(), [true, false]);
        // He takes something back as she has agreed, and both say yes to what was.
        two.says(1, Offer, &[some("arrow", 1)], 0);
        two.says(1, Agree, &[], table);
        two.says(0, Agree, &[], table);
        two.ticks();
        assert!(two.table() > table);
        assert_eq!((two.agreed(), two.has()), ([false; 2], NOTHING));
        // The same offer again changes nothing.
        let table = two.table();
        two.says(0, Agree, &[], table);
        two.says(1, Offer, &[some("arrow", 1)], 0);
        two.ticks();
        assert_eq!((two.table(), two.agreed()), (table, [true, false]));
        // Her own change undoes her yes as well.
        two.says(0, Offer, &[some("coin", 1)], 0);
        two.says(1, Agree, &[], table);
        two.ticks();
        assert_eq!((two.agreed(), two.has()), ([false; 2], NOTHING));
        two.says(0, Offer, &[], 0);
        two.ticks();
        two.agrees();
        two.writes().await;
        let due = [moved(&[("arrow", 1)]), moved(&[("arrow", -1)])];
        assert_eq!((two.has(), two.kept()), (due.clone(), due));

        // A late yes to that one is none to the next.
        let table = two.table();
        two.opens();
        assert!(two.table() > table);
        for old in 0..two.table() {
            two.says(0, Agree, &[], old);
            two.says(1, Agree, &[], old);
        }
        two.ticks();
        assert_eq!(two.agreed(), [false; 2]);
        two.ends();
    }

    #[tokio::test]
    async fn however_often_both_say_yes_it_changes_hands_once() {
        let mut two = Two::new("once").await;
        two.opens();
        two.offers(&hers(), &his());
        let table = two.table();
        for _ in 0..3 {
            two.says(0, Agree, &[], table);
            two.says(1, Agree, &[], table);
        }
        for _ in 0..3 {
            two.ticks();
            two.says(1, Agree, &[], table);
            two.says(0, Agree, &[], table);
        }
        two.writes().await;
        two.writes().await;
        assert_eq!((two.has(), two.kept()), (swapped(), swapped()));
        two.ends();
    }

    #[tokio::test]
    async fn what_is_used_or_dropped_meanwhile_is_off_the_table_and_nobody_has_agreed() {
        let mut two = Two::new("used").await;
        two.opens();
        two.offers(&hers(), &his());
        let table = two.table();
        two.says(1, Agree, &[], table);
        two.says(0, Agree, &[], table);
        // Both have said yes as her sword falls to the ground and most of her coins are paid.
        assert!(two.plays(0).reaches(HERE, drops(1, "iron-sword", 1)));
        assert_eq!(two.plays(0).does(vec![uses(2, "coin", 180)]), 0);
        two.by
            .extend([("iron-sword".into(), -1), ("coin".into(), -180)]);
        two.ticks();
        assert!(two.table() > table);
        assert_eq!(two.agreed(), [false; 2]);
        assert_eq!(
            two.told[1].last().unwrap().theirs,
            [some("coin", 70).wire(1)]
        );
        let gone = moved(&[("coin", -180), ("iron-sword", -1)]);
        assert_eq!(two.has(), [gone.clone(), Vec::new()]);
        assert_eq!(two.plays(0).does(vec![uses(3, "coin", 70)]), 0);
        two.by.insert("coin".into(), -250);
        two.ticks();
        assert!(two.told[1].last().unwrap().theirs.is_empty());
        two.agrees();
        two.writes().await;
        let due = [
            moved(&[("arrow", 5), ("coin", -250), ("iron-sword", -1)]),
            moved(&[("arrow", -5)]),
        ];
        assert_eq!((two.has(), two.kept()), (due.clone(), due));
        two.ends();
    }

    #[tokio::test]
    async fn nothing_changes_hands_that_there_is_no_room_for() {
        let mut two = Two::with("room", &[("iron-sword", 40)]).await;
        two.opens();
        two.offers(&[some("iron-sword", 40)], &his());
        let table = two.table();
        two.agrees();
        two.ticks();
        assert_eq!(two.stands(), [NoRoom; 2]);
        assert_eq!((two.table(), two.agreed()), (table, [false; 2]));
        assert_eq!(two.has(), NOTHING);
        two.says(0, Offer, &[some("iron-sword", 2)], 0);
        two.ticks();
        assert_eq!(two.stands(), [Open; 2]);
        two.agrees();
        two.writes().await;
        let due = [
            moved(&[("arrow", 5), ("iron-sword", -2)]),
            moved(&[("arrow", -5), ("iron-sword", 2)]),
        ];
        assert_eq!((two.has(), two.kept()), (due.clone(), due));
        two.ends();
    }

    #[tokio::test]
    async fn it_ends_with_nothing_moved_if_one_is_there_no_more() {
        let mut two = Two::new("ends").await;
        for how in 0..4 {
            two.beside = true;
            two.opens();
            two.offers(&hers(), &his());
            let table = two.table();
            two.says(1, Agree, &[], table);
            two.ticks();
            two.says(0, Agree, &[], table);
            match how {
                0 => two.says(0, Leave, &[], 0),
                1 => two.says(1, Leave, &[], 0),
                // They died, or went off or below.
                2 => two.beside = false,
                _ => two.plays[0] = None,
            }
            two.ticks();
            assert_eq!(two.told[1].last().unwrap().stands(), Ended);
            assert!(two.trades.idle());
            two.live.write().await.unwrap();
            assert_eq!(two.kept(), NOTHING);
        }
        let (ann, own) = joins(&two.live, "ann", 3).await;
        (two.plays[0], two.own[0]) = (Some(ann), own);
        two.says(1, Agree, &[], 0);
        two.ticks();
        assert_eq!(two.has(), NOTHING);
        two.ends();
    }

    #[tokio::test]
    async fn an_ask_waits_a_while_for_one_who_may_trade_and_does_not() {
        let mut two = Two::new("asks").await;
        two.says(0, Ask, &[], 0);
        two.says(0, Accept, &[], 0);
        two.says(0, Offer, &hers(), 0);
        two.says(1, Agree, &[], 0);
        two.now += ASKED_MS - 1;
        two.ticks();
        assert_eq!((two.stands(), two.table()), ([Asked; 2], 0));
        two.now += 1;
        two.ticks();
        assert_eq!(two.stands(), [Ended; 2]);
        two.says(1, Accept, &[], 0);
        two.ticks();
        assert!(two.trades.idle());

        // Each asks the other.
        two.now += LONGEST_MS;
        two.says(0, Ask, &[], 0);
        two.says(1, Ask, &[], 0);
        two.ticks();
        assert_eq!(two.stands(), [Open; 2]);
        two.says(0, Leave, &[], 0);
        two.ticks();

        two.beside = false;
        two.now += LONGEST_MS;
        two.says(0, Ask, &[], 0);
        two.ticks();
        assert!(two.trades.idle());
        two.beside = true;
        // Nobody is there, or a guest, or they themselves.
        for player in [0, 1, 9] {
            two.told[0].clear();
            let said = ZoneTrade {
                does: Ask.into(),
                player,
                ..ZoneTrade::default()
            };
            two.said(0, &said);
            two.ticks();
            let told = &two.told[0];
            assert_eq!(
                (told.len(), told[0].stands(), told[0].player),
                (1, Ended, player)
            );
            // And one who is no player with a character asks nobody.
            two.said(8, &said);
            assert!(two.trades.idle());
        }
        // One whose slot has no save yet could be had again as they were.
        let (cat, own) = joins(&two.live, "cat", 5).await;
        let ann = two.plays[0].replace(cat);
        two.own[0] = own;
        two.says(1, Ask, &[], 0);
        assert!(two.trades.idle());
        drop(ann);
        two.ends();
    }

    #[tokio::test]
    async fn one_who_asks_again_and_again_waits_longer_each_time() {
        let mut two = Two::new("pesters").await;
        two.tick = 0;
        let mut long = PAUSE_MS;
        for n in 0..9 {
            two.says(0, Ask, &[], 0);
            assert!(!two.trades.idle(), "{n}");
            two.says(n % 2, Leave, &[], 0);
            two.now += long - 1;
            two.told[0].clear();
            two.says(0, Ask, &[], 0);
            assert!(two.trades.idle(), "{n}");
            two.ticks();
            assert_eq!(two.told[0].last().unwrap().stands(), Ended);
            two.now += 1;
            long = (long * 2).min(LONGEST_MS);
        }
        // One who never asked may, at once, and to be asked is no reason to wait either.
        two.says(0, Ask, &[], 0);
        two.says(0, Leave, &[], 0);
        two.says(1, Ask, &[], 0);
        assert!(!two.trades.idle());
        two.says(0, Leave, &[], 0);
        two.now += LONGEST_MS + FORGETS_MS;
        // To leave a table or to lose each other at one is none, but to be asked and lost is.
        for (opens, leaves, idle) in [
            (true, Some(0), false),
            (true, Some(1), false),
            (true, None, false),
            (false, None, true),
        ] {
            two.says(0, Ask, &[], 0);
            if opens {
                two.says(1, Accept, &[], 0);
            }
            if let Some(side) = leaves {
                two.says(side, Leave, &[], 0);
            }
            two.beside = leaves.is_some();
            two.ticks();
            two.beside = true;
            two.says(0, Ask, &[], 0);
            assert_eq!(two.trades.idle(), idle);
            two.says(0, Leave, &[], 0);
            two.now += LONGEST_MS + FORGETS_MS;
        }
        for _ in 0..2 {
            two.says(0, Ask, &[], 0);
            assert!(!two.trades.idle());
            two.says(0, Leave, &[], 0);
            two.now += PAUSE_MS;
        }
        assert_eq!(two.has(), NOTHING);
        two.ends();
    }

    #[tokio::test]
    async fn a_table_is_told_a_few_times_a_second_and_the_last_of_them_always() {
        let mut two = Two::new("often").await;
        two.opens();
        two.tick = 33;
        two.told[1].clear();
        for n in 1..=90 {
            two.says(0, Offer, &[some("coin", n)], 0);
            two.ticks();
        }
        assert!(
            (10..=16).contains(&two.told[1].len()),
            "{}",
            two.told[1].len()
        );
        for _ in 0..7 {
            two.ticks();
        }
        assert_eq!(
            two.told[1].last().unwrap().theirs,
            [some("coin", 90).wire(1)]
        );
        two.says(0, Offer, &[], 0);
        two.ticks();
        two.says(0, Offer, &hers(), 0);
        two.says(1, Leave, &[], 0);
        two.ticks();
        assert_eq!(two.stands(), [Ended; 2]);
        let told = two.told.each_ref().map(Vec::len);
        for _ in 0..20 {
            two.ticks();
        }
        assert_eq!(two.told.each_ref().map(Vec::len), told);
        two.ends();
    }

    #[tokio::test]
    async fn one_who_is_asked_may_ask_someone_else() {
        let mut two = Two::new("else").await;
        two.saves.put("cat", 0, 0, Puts::Save("{}")).unwrap();
        let (mut cat, _own) = joins(&two.live, "cat", 5).await;
        two.says(0, Ask, &[], 0);
        two.ticks();
        // There is nobody of that number, so she still waits for him.
        let ask = |player| ZoneTrade {
            does: Ask.into(),
            player,
            ..ZoneTrade::default()
        };
        two.said(1, &ask(9));
        two.ticks();
        assert_eq!(two.stands(), [Asked; 2]);
        let [ann, bob] = &mut two.plays;
        let mut players: Players = (1..)
            .zip([ann.as_mut().unwrap(), bob.as_mut().unwrap(), &mut cat])
            .collect();
        (two.trades).hears(2, &ask(3), &mut players, |_, _| true, two.now);
        let of = |t: &Trade| t.sides.each_ref().map(|s| s.player);
        assert_eq!(two.trades.all.iter().map(of).collect::<Vec<_>>(), [[2, 3]]);
        two.ticks();
        assert_eq!(two.told[0].last().unwrap().stands(), Ended);
        two.ends();
    }

    #[tokio::test]
    async fn a_page_that_asks_for_its_save_has_nothing_of_a_trade_that_may_fall() {
        let mut two = Two::new("saves").await;
        assert_eq!(two.plays(0).does(vec![takes(1, None, 1)]), 0);
        two.by.insert("coin".into(), 1);
        let asks = |two: &Two| {
            let mut all = two.saves.all("ann").unwrap();
            two.live.over("ann", &mut all);
            all.remove(0).sheet.unwrap().have
        };
        assert_eq!(asks(&two)["coin"], 251);
        two.live.write().await.unwrap();
        two.swaps(&hers(), &his());
        assert_eq!(asks(&two)["coin"], 251);
        two.live.unbinds("cat").await.unwrap();
        assert_eq!(two.kept(), [moved(&[("coin", 1)]), Vec::new()]);
        two.live.unbinds("ann").await.unwrap();
        assert_eq!(asks(&two)["coin"], 151);
        assert_eq!(two.kept(), two.has());
        two.ends();
    }

    #[tokio::test]
    async fn one_the_file_takes_nothing_of_keeps_neither_their_partner_nor_others_from_it() {
        let mut two = Two::new("breaks").await;
        two.saves.put("cat", 0, 0, Puts::Save("{}")).unwrap();
        let (mut cat, _own) = joins(&two.live, "cat", 5).await;
        let file = Connection::open(&two.path).unwrap();
        file.execute_batch(
            "CREATE TRIGGER breaks BEFORE UPDATE OF sheet ON character WHEN OLD.account = 'ann'
             BEGIN SELECT RAISE(ABORT, 'no'); END;",
        )
        .unwrap();
        let had = cat.sheet().have["coin"];
        assert_eq!(cat.does(vec![takes(1, None, 1)]), 0);
        two.swaps(&hers(), &his());
        assert_eq!(two.plays(1).does(vec![takes(1, None, 1)]), 0);
        two.by.insert("coin".into(), 1);
        two.writes().await;
        assert_eq!(two.stands(), [Ended; 2]);
        let due = [Vec::new(), moved(&[("coin", 1)])];
        assert_eq!((two.has(), two.kept()), (due.clone(), due));
        let kept = two.saves.all("cat").unwrap().remove(0).sheet.unwrap();
        assert_eq!(kept.have["coin"], had + 1);
        // Once it does take it, all is well.
        assert_eq!(two.plays(0).does(vec![takes(1, None, 1)]), 0);
        two.by.insert("coin".into(), 2);
        two.writes().await;
        file.execute_batch("DROP TRIGGER breaks").unwrap();
        two.writes().await;
        assert_eq!(two.kept(), two.has());
        two.ends();
    }

    #[tokio::test]
    async fn one_with_as_many_trades_as_are_kept_has_no_other_before_a_save_has_them() {
        let mut two = Two::new("many").await;
        let mut tables = Vec::new();
        for n in 0..16 {
            two.swaps(&[some("coin", 1)], &[]);
            tables.push(two.table());
            two.writes().await;
            assert_eq!(two.stands(), [Done; 2], "{n}");
        }
        let told = |two: &mut Two| -> Vec<u32> {
            two.plays(1).sheet().deals.iter().map(|d| d.table).collect()
        };
        assert_eq!(told(&mut two), tables);
        for side in 0..2 {
            two.says(side, Ask, &[], 0);
            two.ticks();
            assert_eq!(two.told[side].last().unwrap().stands(), Ended);
            assert!(two.trades.idle());
        }
        assert_eq!(told(&mut two), tables);
        for (side, name) in NAMES.iter().enumerate() {
            let said = |settled| Said {
                settled,
                ..Said::default()
            };
            let key = ((*name).into(), 0);
            // Hers is hers to settle, and one of them is enough for one more.
            two.live.saved(&key, said(tables[..1].to_vec()));
            assert!(two.plays(side).trades());
            assert_eq!(two.plays(1).trades(), side == 1);
            two.live.saved(&key, said(tables.clone()));
        }
        for _ in 0..16 {
            assert!(two.plays(0).trades() && two.plays(1).trades());
            two.swaps(&[some("coin", 1)], &[]);
            tables.push(two.table());
            two.writes().await;
        }
        assert_eq!(told(&mut two), tables);
        assert!(!two.plays(0).trades() && !two.plays(1).trades());
        let bob = ("bob".to_owned(), 0);
        let all = Said {
            settled: tables.clone(),
            ..Said::default()
        };
        two.live.saved(&bob, Said::default());
        assert_eq!(told(&mut two), tables, "all may be needed again");
        assert!(!two.plays(1).trades());
        two.live.saved(&bob, all);
        assert_eq!(told(&mut two), tables[16..]);
        assert!(two.plays(1).trades());
        two.writes().await;
        let due = [moved(&[("coin", -32)]), moved(&[("coin", 32)])];
        assert_eq!((two.has(), two.kept()), (due.clone(), due));
        two.ends();
    }

    #[tokio::test]
    async fn trades_of_very_many_piles_wait_for_a_save_and_push_none_out_that_waits() {
        let mut two = Two::new("piles").await;
        two.plays(0).sets("coin", 300);
        two.live.write().await.unwrap();
        two.was = [0, 1].map(|s| two.plays(s).sheet().have);
        let coins = vec![some("coin", 1); piles()];
        two.swaps(&coins, &[]);
        let first = two.table();
        two.writes().await;
        two.swaps(&coins, &[]);
        let tables = [first, two.table()];
        two.writes().await;
        two.opens();
        two.offers(&coins, &[]);
        let told = |two: &mut Two, side| -> Vec<u32> {
            let deals = two.plays(side).sheet().deals;
            deals.iter().map(|d| d.table).collect()
        };
        for _ in 0..2 {
            two.agrees();
            two.ticks();
            assert_eq!((two.stands(), two.agreed()), ([Unsettled; 2], [false; 2]));
            assert_eq!([told(&mut two, 0), told(&mut two, 1)], [tables; 2]);
        }
        // Each has to have settled one, of which the oldest goes.
        for (side, stands) in [(0, Unsettled), (1, Done)] {
            let said = Said {
                settled: tables.to_vec(),
                ..Said::default()
            };
            two.live.saved(&(NAMES[side].into(), 0), said);
            two.agrees();
            two.writes().await;
            assert_eq!(two.stands(), [stands; 2]);
        }
        let last = two.table();
        for side in 0..2 {
            assert_eq!(told(&mut two, side), [tables[1], last]);
        }
        let all = 3 * piles() as i64;
        let due = [moved(&[("coin", -all)]), moved(&[("coin", all)])];
        assert_eq!((two.has(), two.kept()), (due.clone(), due));
        two.ends();
    }

    #[tokio::test]
    async fn an_offer_keeps_nothing_that_no_page_sets() {
        let mut two = Two::new("extra").await;
        two.opens();
        let extra = Loose {
            tier: 3,
            of: Some("x".repeat(48)),
            ..some("coin", 1)
        };
        two.offers(&[extra], &[]);
        assert_eq!(
            two.told[1].last().unwrap().theirs,
            [some("coin", 1).wire(1)]
        );
        two.ends();
    }

    #[tokio::test]
    async fn a_zone_that_starts_anew_gives_no_table_the_number_of_a_trade_that_is_kept() {
        assert_ne!(Trades::default().last, Trades::default().last);
        let mut two = Two::new("numbers").await;
        two.swaps(&hers(), &his());
        let table = two.table();
        two.writes().await;
        // By chance it comes to the same.
        two.trades.last = table - 2;
        two.opens();
        two.offers(&[some("coin", 1)], &[]);
        assert_eq!(two.table(), table);
        two.agrees();
        two.ticks();
        assert_eq!((two.agreed(), two.stands()), ([false; 2], [Open; 2]));
        assert!(two.table() > table);
        assert_eq!(two.has(), swapped());
        two.agrees();
        two.writes().await;
        let tables = two.plays(0).sheet().deals.into_iter().map(|d| d.table);
        assert_eq!(tables.collect::<Vec<_>>(), [table, table + 1]);
        assert_eq!(two.has(), two.kept());

        // Nor one that a save has settled, which would be passed over there.
        let settled = vec![table, table + 1];
        for name in NAMES {
            let said = Said {
                settled: settled.clone(),
                ..Said::default()
            };
            two.live.saved(&(name.into(), 0), said);
        }
        two.trades.last = table - 2;
        two.opens();
        two.offers(&[some("coin", 1)], &[]);
        for _ in 0..3 {
            two.agrees();
            two.ticks();
        }
        two.writes().await;
        let deals = two.plays(0).sheet().deals;
        assert_eq!((deals.len(), deals[2].table), (3, table + 2));
        two.ends();
    }

    #[tokio::test]
    async fn who_trades_is_not_there_for_a_third() {
        let mut two = Two::new("third").await;
        two.saves.put("cat", 0, 0, Puts::Save("{}")).unwrap();
        let (mut cat, mut own) = joins(&two.live, "cat", 5).await;
        two.opens();
        let ask = ZoneTrade {
            does: Ask.into(),
            player: 1,
            ..ZoneTrade::default()
        };
        let [ann, bob] = &mut two.plays;
        let mut players: Players = (1..)
            .zip([ann.as_mut().unwrap(), bob.as_mut().unwrap(), &mut cat])
            .collect();
        two.trades.hears(3, &ask, &mut players, |_, _| true, NOW);
        let told = ZoneServerMessage::decode(own.try_recv().unwrap()).unwrap();
        assert_eq!(
            told,
            ZoneServerMessage::decode(crate::hub::framed(
                kbve_proto::kbve::chuckrpg::v1::zone_server_message::Message::Table(ended(1)),
            ))
            .unwrap()
        );
        assert_eq!(two.trades.all.len(), 1);
        two.ends();
    }

    #[tokio::test]
    async fn a_save_that_fails_keeps_both_as_they_were_until_it_does_not() {
        let mut two = Two::new("fails").await;
        two.swaps(&hers(), &his());
        let other = Connection::open(&two.path).unwrap();
        let named = |from: &str, to: &str| {
            let renames = format!("ALTER TABLE {from} RENAME TO {to}");
            other.execute_batch(&renames).unwrap();
        };
        named("character", "elsewhere");
        assert!(two.live.write().await.is_err());
        named("elsewhere", "character");
        two.ticks();
        assert_eq!(two.stands(), [Open; 2]);
        // As a zone that is killed here leaves it.
        assert_eq!((two.has(), two.kept()), (swapped(), NOTHING));
        let next = Live::new(Saves::open(&two.path).unwrap());
        for (name, was) in NAMES.iter().zip(&two.was) {
            let held = next.saves.all(name).unwrap().remove(0).sheet.unwrap();
            assert_eq!(held.have, *was);
        }
        two.writes().await;
        assert_eq!(two.stands(), [Done; 2]);
        assert_eq!((two.has(), two.kept()), (swapped(), swapped()));
        two.ends();
    }

    #[tokio::test]
    async fn if_one_is_another_zones_the_other_has_theirs_back_and_what_rested_on_it_falls() {
        for (lost, name) in NAMES.into_iter().enumerate() {
            let mut two = Two::new(&format!("lost-{lost}")).await;
            two.swaps(&hers(), &his());
            let next = Live::new(Saves::open(&two.path).unwrap());
            let (there, _) = joins(&next, name, 9).await;
            // Whoever stays uses some of what came to them, and something of their own.
            let stays = 1 - lost;
            let had = two.was[stays]["coin"] as i32;
            let (all, own) = if stays == 1 {
                (uses(1, "coin", had + 1), "arrow")
            } else {
                (uses(1, "arrow", 21), "coin")
            };
            assert_eq!(two.plays(stays).does(vec![all, uses(2, own, 1)]), 0);
            two.by.insert(own.into(), -1);
            two.live.write().await.unwrap();
            two.ticks();
            assert_eq!(two.told[stays].last().unwrap().stands(), Ended);
            assert!(two.told.iter().flatten().all(|t| t.stands() != Done));
            let mut due = NOTHING;
            due[stays] = moved(&[(own, -1)]);
            assert_eq!(two.kept(), due);
            let stayed = two.plays(stays).sheet();
            assert_eq!((stayed.ack(stays as u32 + 1), stayed.deals.len()), (2, 0));
            let sheets = [0, 1].map(|s| {
                if s == lost {
                    there.sheet()
                } else {
                    stayed.clone()
                }
            });
            assert_eq!(two.since(sheets), due);
            assert!(two.plays(stays).trades());
            two.ends();
        }
    }

    #[tokio::test]
    async fn an_altar_paid_with_what_a_trade_brought_lets_nobody_go_whose_trade_falls() {
        for falls in [false, true] {
            let mut two = Two::new(&format!("altar-{falls}")).await;
            let spent = two.was[1]["coin"] as i32 - 10;
            assert_eq!(two.plays(1).does(vec![uses(1, "coin", spent)]), 0);
            two.by.insert("coin".into(), -i64::from(spent));
            two.writes().await;
            two.swaps(&hers(), &his());
            let mut pays = uses(2, "coin", 50);
            pays.by = "altar".into();
            let below = Afoot {
                place: Some(Place {
                    below: true,
                    ..Place::default()
                }),
                ..Afoot::default()
            };
            let mut tally = Tally::default();
            two.plays(1).weigh(vec![pays], &below, &mut tally);
            let next = Live::new(Saves::open(&two.path).unwrap());
            let there = match falls {
                true => Some(joins(&next, "ann", 9).await.0),
                false => None,
            };
            for _ in 0..20 {
                two.ticks();
            }
            assert_eq!(two.told[1].last().unwrap().stands(), Open);
            two.live.write().await.unwrap();
            two.ticks();
            let stands = if falls { Ended } else { Done };
            assert_eq!(two.told[1].last().unwrap().stands(), stands);
            let bob = two.plays(1).sheet();
            let denied = if falls { vec![(2, 2)] } else { vec![] };
            assert_eq!((bob.ack(2), &bob.denied), (2, &denied));
            two.live.write().await.unwrap();
            let kept = two.saves.all("bob").unwrap().remove(0).sheet.unwrap();
            assert_eq!(kept.denied, denied);
            let coins = if falls { 10 } else { 60 };
            assert_eq!((bob.have["coin"], kept.have["coin"]), (coins, coins));
            if !falls {
                *two.by.get_mut("coin").unwrap() -= 50;
            }
            let ann = there.as_ref().map(|p| p.sheet());
            let ann = ann.unwrap_or_else(|| two.plays(0).sheet());
            two.since([ann, bob]);
            two.ends();
        }
    }

    #[tokio::test]
    async fn what_a_trade_brought_and_refused_goods_gave_back_goes_with_the_trade() {
        for falls in [false, true] {
            let mut sheet = Sheet::default();
            sheet.overdoes(0, NOW);
            let takes = sheet.have;
            let more: Vec<_> = takes.iter().map(|(i, n)| (&**i, *n)).collect();
            let mut two = Two::with(&format!("refund-{falls}"), &more).await;
            let [mut pays, mut made] = two.plays(1).overdoes();
            (pays.seq, made.seq) = (1, 2);
            let gives: Vec<_> = takes.iter().map(|(i, n)| some(i, *n)).collect();
            two.swaps(&gives, &[]);
            assert_eq!(two.plays(1).does(vec![pays]), 0);
            assert_eq!(two.plays(1).does(vec![made.clone()]), 1);
            let next = Live::new(Saves::open(&two.path).unwrap());
            let there = match falls {
                true => Some(joins(&next, "ann", 9).await.0),
                false => None,
            };
            two.live.write().await.unwrap();
            two.ticks();
            let stands = if falls { Ended } else { Done };
            assert_eq!(two.told[1].last().unwrap().stands(), stands);
            assert_eq!(two.plays(1).does(vec![made]), 0);
            two.live.write().await.unwrap();
            let bob = two.plays(1).sheet();
            let kept = two.saves.all("bob").unwrap().remove(0).sheet.unwrap();
            assert_eq!(kept.have, bob.have);
            let ann = there.as_ref().map(|p| p.sheet());
            let ann = ann.unwrap_or_else(|| two.plays(0).sheet());
            let [_, his] = two.since([ann, bob]);
            let all: Vec<_> = more.iter().map(|&(i, n)| (i, i64::from(n))).collect();
            assert_eq!(his, if falls { Vec::new() } else { moved(&all) });
            two.ends();
        }
    }

    #[tokio::test]
    async fn one_who_is_erased_or_loaded_anew_before_the_write_takes_the_trade_back() {
        let mut two = Two::new("erased").await;
        two.swaps(&hers(), &his());
        let ann = two.live.find(&("ann".into(), 0)).unwrap();
        two.saves.put("ann", 0, 1, Puts::Empty).unwrap();
        two.live.forget(&ann);
        two.live.write().await.unwrap();
        two.ticks();
        assert_eq!(two.told[1].last().unwrap().stands(), Ended);
        let bob = Saves::open(&two.path)
            .unwrap()
            .all("bob")
            .unwrap()
            .remove(0);
        assert_eq!(bob.sheet.unwrap().have, two.was[1]);
        assert_eq!(two.plays(1).sheet().have, two.was[1]);
        two.ends();
    }

    #[tokio::test]
    async fn what_was_given_away_and_was_never_theirs_takes_the_trade_with_it() {
        let mut two = Two::new("chest").await;
        let next = Live::new(Saves::open(&two.path).unwrap());
        two.saves.put("cat", 0, 0, Puts::Save("{}")).unwrap();
        let (mut cat, _) = joins(&next, "cat", 5).await;
        let [(chest, most), _] = chests();
        assert_eq!(cat.does(vec![takes(1, Some(chest), most)]), 0);
        next.write().await.unwrap();
        // This zone has not heard that it is empty.
        assert_eq!(two.plays(0).does(vec![takes(1, Some(chest), most)]), 0);
        two.by.insert("coin".into(), most.into());
        let all = 250 + most;
        two.swaps(&[some("coin", all)], &his());
        let gives = i64::from(all) - i64::from(most);
        let due = [
            moved(&[("arrow", 5), ("coin", -gives)]),
            moved(&[("arrow", -5), ("coin", all.into())]),
        ];
        assert_eq!(two.has(), due);
        two.by.clear();
        two.writes().await;
        assert_eq!(two.stands(), [Ended; 2]);
        assert_eq!((two.has(), two.kept()), (NOTHING, NOTHING));
        two.ends();
    }

    #[tokio::test]
    async fn a_trade_struck_during_a_write_waits_for_the_next() {
        let mut two = Two::new("during").await;
        assert_eq!(two.plays(0).does(vec![takes(1, None, 1)]), 0);
        two.by.insert("coin".into(), 1);
        let file = Connection::open(&two.path).unwrap();
        file.execute_batch("BEGIN IMMEDIATE").unwrap();
        let writing = tokio::spawn({
            let live = two.live.clone();
            async move { live.write().await }
        });
        tokio::time::sleep(Duration::from_millis(200)).await;
        two.swaps(&hers(), &his());
        file.execute_batch("COMMIT").unwrap();
        writing.await.unwrap().unwrap();
        two.ticks();
        assert_eq!(two.kept(), [moved(&[("coin", 1)]), Vec::new()]);
        assert_eq!(two.stands(), [Open; 2]);
        two.writes().await;
        assert_eq!(two.stands(), [Done; 2]);
        let mut due = swapped();
        due[0][1].1 += 1;
        assert_eq!((two.has(), two.kept()), (due.clone(), due));
        two.ends();
    }

    #[tokio::test]
    async fn a_trade_struck_during_a_write_that_does_not_stand_falls_with_it() {
        for lost in [false, true] {
            let mut two = Two::new(&format!("during-{lost}")).await;
            let next = Live::new(Saves::open(&two.path).unwrap());
            let [(chest, most), _] = chests();
            let had = two.was[0]["coin"];
            let mut there = None;
            if lost {
                there = Some(joins(&next, "ann", 9).await);
                assert_eq!(two.plays(0).does(vec![takes(1, None, 1)]), 0);
            } else {
                two.saves.put("cat", 0, 0, Puts::Save("{}")).unwrap();
                let (mut cat, _) = joins(&next, "cat", 5).await;
                assert_eq!(cat.does(vec![takes(1, Some(chest), most)]), 0);
                next.write().await.unwrap();
                assert_eq!(two.plays(0).does(vec![takes(1, Some(chest), most)]), 0);
            }
            let file = Connection::open(&two.path).unwrap();
            file.execute_batch("BEGIN IMMEDIATE").unwrap();
            let writing = tokio::spawn({
                let live = two.live.clone();
                async move { live.write().await }
            });
            tokio::time::sleep(Duration::from_millis(200)).await;
            two.swaps(&[some("coin", had + 1)], &his());
            file.execute_batch("COMMIT").unwrap();
            writing.await.unwrap().unwrap();
            two.ticks();
            assert_eq!(two.told[1].last().unwrap().stands(), Ended);
            assert_eq!(two.kept(), NOTHING);
            assert_eq!(two.plays(1).sheet().have, two.was[1]);
            let hers = there.map_or_else(|| two.plays(0).sheet(), |(ann, _)| ann.sheet());
            assert_eq!(hers.have, two.was[0]);
            two.ends();
        }
    }

    #[tokio::test]
    async fn what_the_file_has_of_one_stays_when_the_others_write_takes_their_trade_down() {
        let kind = ZoneSourceKind::Prop;
        let holds = |id: &&str| sources::held(kind, id).unwrap()[0];
        let chest = sources::all(kind).find(|id| holds(id).0 == "coin" && holds(id).1 > 3);
        let (chest, most) = (chest.unwrap(), holds(&chest.unwrap()).1);
        // Whose write comes first is by chance.
        for n in 0..6 {
            let mut two = Two::new(&format!("batch-{n}")).await;
            for name in ["cat", "eve"] {
                two.saves.put(name, 0, 0, Puts::Save("{}")).unwrap();
            }
            let next = Live::new(Saves::open(&two.path).unwrap());
            let (mut cat, _) = joins(&next, "cat", 5).await;
            let (mut eve, _) = joins(&two.live, "eve", 6).await;
            let had = eve.sheet().have;
            assert_eq!(cat.does(vec![takes(1, Some(chest), most - 1)]), 0);
            next.write().await.unwrap();
            assert_eq!(two.plays(0).does(vec![takes(1, Some(chest), most - 2)]), 0);
            assert_eq!(two.plays(1).does(vec![takes(1, Some(chest), 1)]), 0);

            let file = Connection::open(&two.path).unwrap();
            file.execute_batch("BEGIN IMMEDIATE").unwrap();
            let writing = tokio::spawn({
                let live = two.live.clone();
                async move { live.write().await }
            });
            tokio::time::sleep(Duration::from_millis(200)).await;
            assert_eq!(eve.does(vec![takes(1, Some(chest), 1)]), 0);
            two.swaps(&[some("coin", 1)], &[some("arrow", 1)]);
            file.execute_batch("COMMIT").unwrap();
            writing.await.unwrap().unwrap();
            two.ticks();
            assert_eq!(two.stands(), [Ended; 2]);
            two.by.insert("coin".into(), 1);
            let due = [Vec::new(), moved(&[("coin", 1)])];
            assert_eq!((two.has(), two.kept()), (due.clone(), due));
            assert_eq!(eve.sheet().have, had);
            two.live.write().await.unwrap();
            two.ends();
        }
    }

    #[tokio::test]
    async fn one_who_joins_again_before_it_is_written_hears_all_they_have_once_it_is() {
        let mut two = Two::new("again").await;
        two.swaps(&hers(), &his());
        two.plays[1] = None;
        let bob = two.live.find(&("bob".into(), 0)).unwrap();
        // As `Live::take` would hand it on, but for its write.
        let held = crate::live::tests::held(&bob);
        let (tells, own) = mpsc::channel(OWNS);
        (two.plays[1], two.own[1]) = (Some(Plays::new(held, 7, tells)), own);
        two.told[1].clear();
        for _ in 0..10 {
            two.ticks();
        }
        assert!(two.sheets[1].is_none(), "it may still fall");
        two.says(1, Ask, &[], 0);
        two.ticks();
        assert_eq!(two.told[1].pop().unwrap().stands(), Ended);
        two.writes().await;
        assert_eq!(two.told[0].last().unwrap().stands(), Done);
        assert!(two.told[1].is_empty());
        assert_eq!(
            two.sheets[1].as_ref().unwrap().deals[0].got[1],
            sword().wire(2)
        );
        assert_eq!((two.has(), two.kept()), (swapped(), swapped()));
        // What this page did before it heard is in its save, and what came is not.
        assert_eq!(two.plays(1).does(vec![takes(1, None, 1)]), 0);
        two.live.saved(&("bob".into(), 0), Said::at((7, 1)));
        assert_eq!(two.plays(1).sheet().deals.len(), 1);
        two.ends();
    }

    #[tokio::test]
    async fn what_a_new_character_gives_is_found_by_who_has_it() {
        let mut two = Two::new("young").await;
        two.plays(0).ages(1);
        two.plays(1).tires();
        two.plays(1).sets("coin", 250);
        two.live.write().await.unwrap();
        two.was = [0, 1].map(|s| two.plays(s).sheet().have);
        two.opens();
        two.offers(&[some("coin", 100)], &his());
        two.agrees();
        two.ticks();
        assert_eq!((two.stands(), two.has()), ([TooNew; 2], NOTHING));
        // He may give her what he likes, and she him once she is of an age.
        two.plays(0).ages(25);
        two.agrees();
        two.writes().await;
        let due = [
            moved(&[("arrow", 5), ("coin", -100)]),
            moved(&[("arrow", -5), ("coin", 100)]),
        ];
        assert_eq!((two.has(), two.kept()), (due.clone(), due));
        two.ends();
    }

    #[tokio::test]
    async fn an_offer_that_could_not_be_is_none() {
        let mut two = Two::new("odd").await;
        two.opens();
        two.offers(&his(), &his());
        let coin = some("coin", 1);
        let odd = [
            vec![some("no-such-thing", 1)],
            vec![some("", 1)],
            vec![some("coin", 0)],
            vec![coin.clone(); piles() + 1],
            vec![Loose {
                wear: u32::MAX,
                ..coin.clone()
            }],
            vec![Loose {
                tier: u32::MAX,
                ..coin.clone()
            }],
            vec![Loose {
                print: Some(0),
                ..coin.clone()
            }],
            vec![Loose {
                print: Some(9),
                ..some("old-polaroid", 1)
            }],
            vec![Loose {
                sigil: Some("coin".into()),
                ..coin.clone()
            }],
            vec![Loose {
                of: Some("<b>".into()),
                ..coin.clone()
            }],
        ];
        for offer in odd {
            let table = two.table();
            two.says(1, Agree, &[], table);
            two.says(0, Offer, &offer, 0);
            two.ticks();
            assert_eq!(two.told[0].last().unwrap().mine, [his()[0].wire(1)]);
            assert_eq!(two.agreed(), [false; 2], "{offer:?}");
            assert!(two.table() > table);
        }
        let nothing = ZoneTrade {
            does: Offer.into(),
            items: vec![ZoneLoose::default()],
            ..ZoneTrade::default()
        };
        two.said(0, &nothing);
        for does in [0, 77, -1] {
            let said = ZoneTrade {
                does,
                ..nothing.clone()
            };
            two.said(0, &said);
        }
        // More than there is is as much as there is, however it is counted.
        two.offers(&[some("coin", u32::MAX), some("coin", u32::MAX)], &[]);
        assert_eq!(
            two.told[0].last().unwrap().mine,
            [some("coin", 250).wire(1)]
        );
        two.agrees();
        two.writes().await;
        let due = [moved(&[("coin", -250)]), moved(&[("coin", 250)])];
        assert_eq!((two.has(), two.kept()), (due.clone(), due));
        two.ends();
    }
}
