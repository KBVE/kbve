//! What each player is told of in a snapshot: all of what is near them, and of
//! the other players only where they are, once in `TELLS` ticks.

use std::collections::{BTreeMap, BTreeSet};

use bytes::Bytes;
use kbve_proto::kbve::chuckrpg::v1::{ZonePlayer, ZoneSnapshot};
use kbve_proto::kbve::common::v1::Vec3F;
use prost::Message;
use prost::encoding::{WireType, encode_key, encode_varint, message, uint64};
use psx_sim::PlayerId;
use psx_sim::cage;
use psx_sim::foe::Stood;
use psx_sim::folk::FIRST;
use psx_sim::raid;
use psx_sim::zone::{SHOWS, TELLS};

/// From how near someone, or one who goes with them, is told of in full, and
/// until how far off, metres. A page draws them from 110 to 125.
const NEAR: f32 = 120.0;
const LEAVES: f32 = 135.0;

/// Each player's own snapshot.
pub type Frames = BTreeMap<PlayerId, Bytes>;

#[derive(Default)]
pub struct Sight {
    /// Whom each player is told of in full.
    near: BTreeMap<PlayerId, BTreeSet<PlayerId>>,
    /// Whether each was in the dungeon when last told of.
    below: BTreeMap<PlayerId, bool>,
    /// Who has left since.
    left: Vec<PlayerId>,
}

/// A thing as it is in each frame that has it.
struct Piece<T> {
    of: T,
    wire: Vec<u8>,
}

/// The fields of `ZoneSnapshot`, and its own in `ZoneServerMessage`.
const TICK: u32 = 1;
const PLAYERS: u32 = 2;
const MEMBERS: u32 = 3;
const CREATURES: u32 = 4;
const FOES: u32 = 5;
const SNAPSHOT: u32 = 2;

fn wire(field: u32, of: &impl Message) -> Vec<u8> {
    let mut wire = Vec::new();
    message::encode(field, of, &mut wire);
    wire
}

fn pieces<T: Message>(field: u32, all: Vec<T>) -> Vec<Piece<T>> {
    let piece = |of| Piece {
        wire: wire(field, &of),
        of,
    };
    all.into_iter().map(piece).collect()
}

fn flat(foot: Option<Vec3F>) -> [f32; 3] {
    foot.map_or([0.0; 3], |f| [f.x, f.y, f.z])
}

/// How far `p` is from `eye`, or the nearest who goes with them.
fn far(eye: &ZonePlayer, p: &ZonePlayer) -> f32 {
    if eye.below != p.below {
        return f32::INFINITY;
    }
    let from = flat(eye.foot);
    std::iter::once(p.foot)
        .chain(p.allies.iter().map(|a| a.foot))
        .map(|foot| {
            let mut at = flat(foot);
            if p.below {
                at = cage::beside(at, from);
            }
            (at[0] - from[0]).hypot(at[2] - from[2])
        })
        .fold(f32::INFINITY, f32::min)
}

impl Sight {
    pub fn leaves(&mut self, id: PlayerId) {
        self.near.remove(&id);
        self.below.remove(&id);
        self.left.push(id);
    }

    /// What of `all` each player is told.
    pub fn frames(&mut self, all: ZoneSnapshot) -> Frames {
        let tells = all.tick.is_multiple_of(TELLS);
        let mut head = Vec::new();
        uint64::encode(TICK, &all.tick, &mut head);
        for player_id in std::mem::take(&mut self.left) {
            let gone = ZonePlayer {
                player_id,
                ..Default::default()
            };
            head.extend(wire(PLAYERS, &gone));
        }
        for member in &all.members {
            head.extend(wire(MEMBERS, member));
        }
        let players = pieces(PLAYERS, all.players);
        // Where each is, and whether all are to hear of it at once: they came, or went below or up.
        let dots: Vec<_> = (players.iter())
            .map(|Piece { of: p, .. }| {
                let dot = ZonePlayer {
                    player_id: p.player_id,
                    foot: p.foot,
                    below: p.below,
                    ..Default::default()
                };
                let moved = self.below.insert(p.player_id, p.below) != Some(p.below);
                (wire(PLAYERS, &dot), moved)
            })
            .collect();
        let creatures = pieces(CREATURES, all.creatures);
        let foes = pieces(FOES, all.foes);

        let mut frames = Frames::new();
        for Piece { of: me, .. } in &players {
            let new = !self.near.contains_key(&me.player_id);
            let near = self.near.entry(me.player_id).or_default();
            // Of themselves they read where they stand, and no more.
            let own = ZonePlayer {
                pose: None,
                allies: Vec::new(),
                ..me.clone()
            };
            let mut parts = vec![head.clone(), wire(PLAYERS, &own)];
            let mut body: Vec<&[u8]> = Vec::new();
            for (Piece { of: p, wire }, (dot, moved)) in players.iter().zip(&dots) {
                if p.player_id == me.player_id {
                    continue;
                }
                let within = if near.contains(&p.player_id) {
                    LEAVES
                } else {
                    NEAR
                };
                if far(me, p) <= within {
                    near.insert(p.player_id);
                    body.push(wire);
                } else {
                    let goes = near.remove(&p.player_id);
                    if tells || new || *moved || goes {
                        body.push(dot);
                    }
                }
            }
            near.retain(|id| self.below.contains_key(id));
            let eye = flat(me.foot);
            body.extend(creatures.iter().filter_map(|Piece { of: c, wire }| {
                let [x, _, z] = flat(c.foot);
                let by = !me.below && (x - eye[0]).hypot(z - eye[2]) < SHOWS;
                // The village's hurt are told of to all, who else would take them for well.
                (by || c.creature_id >= FIRST).then_some(&wire[..])
            }));
            body.extend(foes.iter().filter_map(|Piece { of: f, wire }| {
                let at = Stood {
                    foot: flat(f.foot),
                    yaw: f.yaw,
                    pitch: f.pitch,
                    below: f.below,
                };
                (at.shows(eye, me.below) || raid::is(&f.id)).then_some(&wire[..])
            }));
            let long: usize = parts.iter().map(Vec::len).sum::<usize>()
                + body.iter().map(|b| b.len()).sum::<usize>();
            let mut frame = Vec::with_capacity(long + 8);
            encode_key(SNAPSHOT, WireType::LengthDelimited, &mut frame);
            encode_varint(long as u64, &mut frame);
            for part in parts.drain(..) {
                frame.extend(part);
            }
            for part in body {
                frame.extend(part);
            }
            frames.insert(me.player_id, frame.into());
        }
        frames
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kbve_proto::kbve::chuckrpg::v1::{
        ZoneAlly, ZoneCreature, ZoneFoe, ZoneInput, ZoneMember, ZonePose, ZoneServerMessage,
        ZoneWelcome, zone_server_message,
    };
    use psx_client::{Heard, Predictor};
    use psx_sim::dungeon::{APART, SPAN};
    use psx_sim::zone::TICK_HZ;

    use crate::hub::{EVERY, Hub, NAMES_EVERY, framed};

    const ANN: PlayerId = 1;
    const BOB: PlayerId = 2;

    /// Ann, who stands still, Bob, and what Ann's page has heard of it.
    struct Two {
        sight: Sight,
        all: ZoneSnapshot,
        ann: Predictor,
        /// Whether what is told now is lost on the way.
        lost: bool,
    }

    fn at(x: f32) -> Option<Vec3F> {
        Some(Vec3F { x, y: 0.0, z: 0.0 })
    }

    fn read(frame: Bytes) -> ZoneSnapshot {
        match ZoneServerMessage::decode(frame).unwrap().message {
            Some(zone_server_message::Message::Snapshot(s)) => s,
            other => panic!("{other:?}"),
        }
    }

    fn member(player_id: PlayerId, name: &str) -> ZoneMember {
        ZoneMember {
            player_id,
            name: name.into(),
            look: None,
        }
    }

    impl Two {
        fn apart(x: f32) -> Self {
            let player = |player_id, foot| ZonePlayer {
                player_id,
                foot,
                pose: Some(ZonePose {
                    blows: 7,
                    ..Default::default()
                }),
                ..Default::default()
            };
            let mut ann = Predictor::default();
            ann.hear(&framed(zone_server_message::Message::Welcome(
                ZoneWelcome {
                    player_id: ANN,
                    members: vec![member(ANN, "ann"), member(BOB, "bob")],
                    ..Default::default()
                },
            )));
            let mut two = Self {
                sight: Sight::default(),
                all: ZoneSnapshot {
                    players: vec![player(ANN, at(0.0)), player(BOB, at(x))],
                    ..Default::default()
                },
                ann,
                lost: false,
            };
            two.next();
            two
        }

        fn bob(&mut self) -> &mut ZonePlayer {
            &mut self.all.players[1]
        }

        /// The next snapshot, and what of it Ann is told.
        fn next(&mut self) -> ZoneSnapshot {
            self.all.tick += EVERY;
            let frame = self.sight.frames(self.all.clone())[&ANN].clone();
            if !self.lost {
                self.ann.hear(&frame);
            }
            read(frame)
        }

        fn until_all_are_told(&mut self) {
            self.next();
            while !self.all.tick.is_multiple_of(TELLS) {
                self.next();
            }
        }

        /// Where Ann has Bob, and whether in full.
        fn seen(&self) -> Option<(f32, bool)> {
            let bob = self.ann.others().first()?;
            Some((bob.foot.unwrap().x, bob.pose.is_some()))
        }

        fn named(&self) -> bool {
            self.ann.members().any(|m| m.name == "bob")
        }
    }

    #[test]
    fn who_goes_far_off_is_a_dot_told_of_once_a_second_and_keeps_their_name() {
        let mut two = Two::apart(119.0);
        assert_eq!(two.seen(), Some((119.0, true)));
        two.bob().foot = at(134.0);
        two.next();
        assert_eq!(two.seen(), Some((134.0, true)));
        two.until_all_are_told();
        two.next();
        two.bob().foot = at(136.0);
        two.next();
        assert_eq!(two.seen(), Some((136.0, false)));
        two.bob().foot = at(139.0);
        assert_eq!(two.next().players.len(), 1);
        two.until_all_are_told();
        assert_eq!(two.seen(), Some((139.0, false)));
        let mut told = 0;
        for i in 0..TICK_HZ {
            two.bob().foot = at(140.0 + i as f32);
            told += two.next().players.len() - 1;
            assert!(two.seen().is_some() && two.named());
        }
        assert_eq!(told, 2);
        two.bob().foot = at(125.0);
        two.until_all_are_told();
        assert_eq!(two.seen(), Some((125.0, false)));
        two.bob().foot = at(120.0);
        two.next();
        assert_eq!(two.seen(), Some((120.0, true)));
    }

    #[test]
    fn whoever_a_page_draws_is_told_of_in_each_snapshot_however_fast_they_come() {
        let mut two = Two::apart(140.0);
        // Two at a gallop, toward each other and away again.
        let step = 24.0 * EVERY as f32 / TICK_HZ as f32;
        let there = (0..30).map(|i| 140.0 - step * i as f32);
        assert!(there.clone().next_back().unwrap() < 100.0);
        // A page draws one who comes from 110 m, and one who goes until 125.
        let comes = there.clone().map(|x| (x, NEAR));
        for (x, whole_until) in comes.chain(there.rev().map(|x| (x, 125.0))) {
            two.bob().foot = at(x);
            two.next();
            let (seen, whole) = two.seen().unwrap();
            assert!(x > whole_until || (seen, whole) == (x, true), "{x}: {seen}");
            assert!((seen - x).abs() < 24.5 && (x > 110.0 || seen <= 110.0));
        }
    }

    #[test]
    fn one_in_the_dungeon_under_anothers_feet_is_far_off_and_going_down_is_told_at_once() {
        let mut two = Two::apart(3.0);
        two.bob().below = true;
        two.next();
        let bob = &two.ann.others()[0];
        assert!(bob.below && bob.pose.is_none());
        two.next();
        two.bob().below = false;
        two.next();
        assert_eq!(two.seen(), Some((3.0, true)));
        two.bob().foot = at(500.0);
        two.until_all_are_told();
        two.bob().below = true;
        two.next();
        assert!(two.ann.others()[0].below);
    }

    #[test]
    fn whoever_takes_the_stairs_is_gone_from_the_old_place_with_the_next_snapshot() {
        let mut two = Two::apart(3.0);
        for p in &mut two.all.players {
            p.below = true;
        }
        two.until_all_are_told();
        two.next();
        assert_eq!(two.seen(), Some((3.0, true)));
        two.bob().foot = at(3.0 + SPAN * APART);
        two.next();
        assert_eq!(two.seen(), Some((3.0 + SPAN * APART, false)));
    }

    #[test]
    fn who_rides_along_in_the_lift_is_told_of_in_full_from_whichever_floor() {
        let mut two = Two::apart(3.0);
        let [x, z] = cage::MIDDLE;
        let on = |floor: f32, z| {
            Some(Vec3F {
                x: x + floor * SPAN * APART,
                y: 0.0,
                z,
            })
        };
        for (p, foot) in two
            .all
            .players
            .iter_mut()
            .zip([on(0.0, z), on(0.0, z + 1.0)])
        {
            (p.below, p.foot) = (true, foot);
        }
        two.next();
        // Bob's page has him on the other floor first, and then Ann's follows.
        for (ann, bob) in [(0.0, 2.0), (2.0, 2.0), (2.0, 1.0)] {
            two.all.players[0].foot = on(ann, z);
            two.bob().foot = on(bob, z + 1.0);
            two.next();
            let seen = &two.ann.others()[0];
            assert!(seen.pose.is_some() && seen.foot == on(bob, z + 1.0));
        }
        // Out of the cage he is on a floor of his own.
        two.bob().foot = on(1.0, z - 8.0);
        two.next();
        assert!(two.ann.others()[0].pose.is_none());
    }

    #[test]
    fn who_leaves_is_gone_from_the_next_snapshot_or_from_the_next_that_names_all() {
        for lost in [false, true] {
            let mut two = Two::apart(500.0);
            assert_eq!(two.seen(), Some((500.0, false)));
            two.sight.leaves(BOB);
            two.all.players.pop();
            two.lost = lost;
            two.next();
            two.lost = false;
            two.next();
            assert_eq!((two.seen().is_some(), two.named()), (lost, lost));
            two.until_all_are_told();
            assert_eq!((two.seen(), two.named()), (None, false));
        }
    }

    #[test]
    fn a_telling_that_is_lost_takes_nobody_off_the_map() {
        let mut two = Two::apart(500.0);
        while !(two.all.tick + EVERY).is_multiple_of(TELLS) {
            two.next();
        }
        two.lost = true;
        two.next();
        two.lost = false;
        two.next();
        assert!(two.named());
        assert_eq!(two.seen(), Some((500.0, false)));
    }

    #[test]
    fn who_comes_is_on_the_map_with_their_name_at_once() {
        let mut two = Two::apart(500.0);
        let eve = ZonePlayer {
            player_id: 3,
            foot: at(-400.0),
            ..Default::default()
        };
        two.all.players.push(eve);
        two.all.members = vec![member(3, "eve")];
        two.next();
        two.all.members.clear();
        assert_eq!(two.ann.others().len(), 2);
        two.until_all_are_told();
        assert!(two.ann.members().any(|m| m.name == "eve"));
        assert!(NAMES_EVERY.is_multiple_of(TELLS));
    }

    /// The dungeon, and the pages of all who are in it.
    #[derive(Default)]
    struct Hall {
        hub: Hub,
        pages: BTreeMap<PlayerId, Predictor>,
        seq: u32,
    }

    impl Hall {
        fn enters(&mut self, name: &str, x: f32, page: Predictor) -> PlayerId {
            let id = self.joins(name, x, page);
            self.goes(id, x);
            id
        }

        fn joins(&mut self, name: &str, x: f32, mut page: Predictor) -> PlayerId {
            let joined = self.hub.join("", None, name, at(x), true, None);
            let (id, welcome) = joined.unwrap();
            assert_eq!(page.hear(&welcome), Heard::Welcome(id));
            self.pages.insert(id, page);
            id
        }

        fn parts(&mut self, id: PlayerId) -> Predictor {
            self.hub.leave(id);
            let mut page = self.pages.remove(&id).unwrap();
            page.part();
            page
        }

        fn goes(&mut self, id: PlayerId, x: f32) {
            self.seq += 1;
            let input = ZoneInput {
                seq: self.seq,
                ride: at(x),
                pose: Some(ZonePose::default()),
                ..Default::default()
            };
            self.hub.input(id, &input);
        }

        fn next(&mut self) -> Frames {
            let frames = loop {
                if let Some(frames) = self.hub.tick() {
                    break frames;
                }
            };
            for (id, page) in &mut self.pages {
                page.hear(&frames[id]);
            }
            frames
        }

        /// Whom one's page has, where, and whether in full.
        fn sees(&self, id: PlayerId) -> Vec<(&str, f32, bool)> {
            let page = &self.pages[&id];
            let name = |id| page.members().find(|m| m.player_id == id);
            (page.others().iter())
                .map(|p| {
                    let name = name(p.player_id).map_or("?", |m| m.name.as_str());
                    (name, p.foot.unwrap().x, p.pose.is_some())
                })
                .collect()
        }
    }

    #[test]
    fn who_is_back_has_all_as_it_is_by_then_at_once_and_the_others_have_them() {
        // Another page of theirs takes the seat, or they had no line for so many seconds.
        for seconds in [0, 2, 300] {
            let mut hall = Hall::default();
            let mut enters = |name, x| hall.enters(name, x, Predictor::default());
            let was = enters("ann", 0.0);
            let [bob, cid] = [enters("bob", 3.0), enters("cid", 300.0)];
            let [dan, eve] = [enters("dan", -4.0), enters("eve", 9.0)];
            for _ in 0..4 {
                hall.next();
            }
            let page = hall.parts(was);
            assert!(page.others().is_empty() && page.members().next().is_none());
            if seconds > 0 {
                hall.parts(dan);
                hall.goes(cid, 100.0);
                hall.goes(eve, 400.0);
                hall.next();
                let ticks = seconds * u64::from(TICK_HZ);
                hall.hub.skip(hall.hub.tick_number() + ticks);
            }
            if (hall.hub.tick_number() + EVERY).is_multiple_of(TELLS) {
                hall.next();
            }
            let ann = hall.enters("ann", 0.0, page);
            let told = read(hall.next()[&ann].clone());
            assert!(!told.tick.is_multiple_of(TELLS));
            let there = if seconds > 0 {
                vec![
                    ("bob", 3.0, true),
                    ("cid", 100.0, true),
                    ("eve", 400.0, false),
                ]
            } else {
                vec![
                    ("bob", 3.0, true),
                    ("cid", 300.0, false),
                    ("dan", -4.0, true),
                    ("eve", 9.0, true),
                ]
            };
            assert_eq!(hall.sees(ann), there, "after {seconds} s");
            for (id, (_, _, near)) in [bob, cid].into_iter().zip(there) {
                let hers = hall
                    .sees(id)
                    .into_iter()
                    .filter(|(name, ..)| *name == "ann");
                assert_eq!(hers.collect::<Vec<_>>(), [("ann", 0.0, near)]);
                assert!((hall.pages[&id].others().iter()).all(|p| p.player_id != was));
            }
        }
    }

    #[test]
    fn who_has_joined_and_said_nothing_since_is_told_of_in_full_near_by_and_as_a_dot_far_off() {
        let mut hall = Hall::default();
        let ann = hall.enters("ann", 0.0, Predictor::default());
        hall.joins("bob", 3.0, Predictor::default());
        hall.joins("cid", 300.0, Predictor::default());
        for _ in 0..=TELLS / EVERY {
            hall.next();
            assert_eq!(hall.sees(ann), [("bob", 3.0, true), ("cid", 300.0, false)]);
        }
    }

    /// What a page that knows 6 makes of snapshots: whoever is not in one has left.
    #[derive(Default)]
    struct Before {
        others: Vec<ZonePlayer>,
        names: BTreeSet<PlayerId>,
    }

    impl Before {
        fn hear(&mut self, s: ZoneSnapshot, me: PlayerId) {
            self.names.extend(s.members.iter().map(|m| m.player_id));
            self.others = s.players;
            self.others.retain(|p| p.player_id != me);
            let others = &self.others;
            self.names
                .retain(|id| others.iter().any(|p| p.player_id == *id));
        }
    }

    #[test]
    fn a_page_that_knows_6_loses_who_is_far_off_and_has_their_name_with_the_next_names() {
        let mut hall = Hall::default();
        let ann = hall.enters("ann", 0.0, Predictor::default());
        let bob = hall.enters("bob", 3.0, Predictor::default());
        let mut old = Before::default();
        let next = |hall: &mut Hall, old: &mut Before| {
            let frame = hall.next()[&ann].clone();
            old.hear(read(frame), ann);
        };
        next(&mut hall, &mut old);
        assert!(old.others[0].pose.is_some() && old.names.contains(&bob));

        hall.goes(bob, 500.0);
        let mut told = 0;
        for _ in 0..NAMES_EVERY / EVERY {
            next(&mut hall, &mut old);
            assert!((old.others.iter()).all(|p| p.foot == at(500.0) && p.pose.is_none()));
            told += old.others.len() as u64;
        }
        assert_eq!(told, 1 + NAMES_EVERY / TELLS);

        // Without a name they have no body.
        hall.goes(bob, 3.0);
        let mut nameless = 0;
        loop {
            next(&mut hall, &mut old);
            assert!(old.others[0].foot == at(3.0) && old.others[0].pose.is_some());
            if old.names.contains(&bob) {
                break;
            }
            nameless += EVERY;
        }
        assert!((1..NAMES_EVERY).contains(&nameless), "{nameless} ticks");

        // Who leaves is nowhere for one snapshot, and then gone.
        hall.parts(bob);
        next(&mut hall, &mut old);
        assert_eq!(old.others[0].foot, None);
        next(&mut hall, &mut old);
        assert!(old.others.is_empty());
    }

    #[test]
    fn a_companion_near_by_has_who_they_go_with_told_of_in_full() {
        let mut two = Two::apart(170.0);
        assert_eq!(two.seen(), Some((170.0, false)));
        two.bob().allies = vec![ZoneAlly {
            foot: at(115.0),
            ..Default::default()
        }];
        two.next();
        assert_eq!(two.ann.others()[0].allies.len(), 1);
    }

    #[test]
    fn of_themselves_a_player_is_told_where_they_stand_and_no_more() {
        let mut two = Two::apart(5.0);
        two.all.players[0].allies = vec![ZoneAlly::default()];
        let own = two.next().players[0].clone();
        assert_eq!((own.player_id, own.foot), (ANN, at(0.0)));
        assert!(own.pose.is_none() && own.allies.is_empty());
    }

    #[test]
    fn creatures_and_foes_are_told_of_as_if_nobody_else_were_there_but_for_raiders_and_the_hurt() {
        let creature = |creature_id, x| ZoneCreature {
            creature_id,
            foot: at(x),
            ..Default::default()
        };
        let foe = |id: &str, x, below| ZoneFoe {
            id: id.into(),
            foot: at(x),
            below,
            ..Default::default()
        };
        let mut two = Two::apart(500.0);
        two.all.creatures = vec![
            creature(1, 109.0),
            creature(2, 111.0),
            creature(FIRST, 500.0),
        ];
        two.all.foes = vec![
            foe("a", 89.0, false),
            foe("b", 91.0, false),
            foe("c", 3.0, true),
            foe("raid 4 0", 500.0, false),
        ];
        let told = |s: &ZoneSnapshot| {
            let creatures: Vec<_> = s.creatures.iter().map(|c| c.creature_id).collect();
            let foes: Vec<_> = s.foes.iter().map(|f| f.id.clone()).collect();
            (creatures, foes.join(" "))
        };
        let s = two.next();
        assert_eq!(told(&s), (vec![1, FIRST], "a raid 4 0".into()));
        two.all.players[0].below = true;
        let s = two.next();
        assert_eq!(told(&s), (vec![FIRST], "c raid 4 0".into()));
    }

    /// How far from Bob one who goes with him may be.
    const STRAYS: f32 = 60.0;

    /// The rule of `frames`, worked out for each pair by itself.
    #[derive(Default)]
    struct Plain {
        met: BTreeSet<PlayerId>,
        near: BTreeSet<(PlayerId, PlayerId)>,
        below: BTreeMap<PlayerId, bool>,
    }

    impl Plain {
        fn told(&mut self, all: &ZoneSnapshot) -> BTreeMap<PlayerId, Vec<ZonePlayer>> {
            let tells = all.tick.is_multiple_of(TELLS);
            let moved: Vec<_> = (all.players.iter())
                .map(|p| self.below.insert(p.player_id, p.below) != Some(p.below))
                .collect();
            let mut each = BTreeMap::new();
            for me in &all.players {
                let new = self.met.insert(me.player_id);
                let eye = flat(me.foot);
                let mut told = vec![ZonePlayer {
                    pose: None,
                    allies: Vec::new(),
                    ..me.clone()
                }];
                for (p, moved) in all.players.iter().zip(&moved) {
                    if p.player_id == me.player_id {
                        continue;
                    }
                    let pair = (me.player_id, p.player_id);
                    let within = if self.near.contains(&pair) {
                        LEAVES
                    } else {
                        NEAR
                    };
                    let mut feet = vec![p.foot];
                    feet.extend(p.allies.iter().map(|a| a.foot));
                    let by = feet.into_iter().any(|foot| {
                        let mut at = flat(foot);
                        if p.below {
                            at = cage::beside(at, eye);
                        }
                        (at[0] - eye[0]).hypot(at[2] - eye[2]) <= within
                    });
                    if by && me.below == p.below {
                        self.near.insert(pair);
                        told.push(p.clone());
                        continue;
                    }
                    let goes = self.near.remove(&pair);
                    if tells || new || *moved || goes {
                        told.push(ZonePlayer {
                            player_id: p.player_id,
                            foot: p.foot,
                            below: p.below,
                            ..Default::default()
                        });
                    }
                }
                each.insert(me.player_id, told);
            }
            each
        }
    }

    /// Ann, Bob and one who goes with Bob, and whether Ann and Bob are below.
    fn pair(
        ann: [f32; 2],
        bob: [f32; 2],
        with: Option<[f32; 2]>,
        below: [bool; 2],
    ) -> ZoneSnapshot {
        let foot = |[x, z]: [f32; 2]| Some(Vec3F { x, y: 0.0, z });
        let player = |player_id, at, below, with: Option<[f32; 2]>| ZonePlayer {
            player_id,
            foot: foot(at),
            yaw: 0.5,
            pitch: -0.25,
            rise: Some(1.5),
            ack: 9,
            riding: true,
            pose: Some(ZonePose::default()),
            allies: (with.into_iter())
                .map(|at| ZoneAlly {
                    number: 1,
                    foot: foot(at),
                    ..Default::default()
                })
                .collect(),
            below,
        };
        ZoneSnapshot {
            players: vec![
                player(ANN, ann, below[0], Some(ann)),
                player(BOB, bob, below[1], with),
            ],
            ..Default::default()
        }
    }

    /// Whether Ann is told of Bob in full in the last of them. All are to be as `Plain` has them.
    fn full(all: impl IntoIterator<Item = ZoneSnapshot>) -> bool {
        let (mut sight, mut plain, mut full) = (Sight::default(), Plain::default(), false);
        for (k, mut s) in all.into_iter().enumerate() {
            s.tick = (k as u64 + 1) * EVERY;
            let told = plain.told(&s);
            for (id, frame) in sight.frames(s) {
                assert_eq!(read(frame).players, told[&id], "snapshot {k}, player {id}");
            }
            full = told[&ANN]
                .iter()
                .any(|p| p.player_id == BOB && p.pose.is_some());
        }
        full
    }

    #[test]
    fn what_each_is_told_is_by_the_plain_rule_at_every_distance_above_and_below() {
        let steps = [
            0.0, 119.9, 120.0, 120.1, 134.9, 135.0, 135.1, 179.9, 180.0, 180.1, 194.9, 195.0,
            195.1, 195.9, 196.0, 196.1, 300.0,
        ];
        for below in [[false; 2], [true; 2], [false, true], [true, false]] {
            for with in [None, Some(-STRAYS), Some(0.0), Some(STRAYS)] {
                let at = |x: f32| pair([0.0; 2], [x, 0.0], with.map(|w| [x + w, 0.0]), below);
                for from in steps {
                    for to in steps {
                        full([from, from, to, to, from].map(at));
                    }
                }
                let back = steps.into_iter().chain(steps.into_iter().rev());
                full(back.map(at));
            }
        }
    }

    #[test]
    fn one_who_goes_with_them_keeps_a_player_near_from_195_m_and_not_from_further() {
        let at = |x: f32| pair([0.0; 2], [x, 0.0], Some([x - STRAYS, 0.0]), [false; 2]);
        for (from, to, stays) in [
            (100.0, 195.0, true),
            (100.0, 195.1, false),
            (100.0, 197.0, false),
            (300.0, 180.0, true),
            (300.0, 180.1, false),
        ] {
            assert_eq!(full([at(from), at(to)]), stays, "{from} to {to}");
        }
        let alone = |x: f32| pair([0.0; 2], [x, 0.0], None, [false; 2]);
        assert!(full([alone(100.0), alone(135.0)]));
        assert!(!full([alone(100.0), alone(135.1)]));
    }

    #[test]
    fn one_who_goes_with_them_and_stands_in_the_lift_has_them_near_from_another_floor() {
        let [x, z] = cage::MIDDLE;
        let floor = SPAN * APART;
        let on = |bob: f32, with: f32| {
            pair(
                [x, z],
                [x + floor, z - bob],
                Some([x + floor, z - with]),
                [true; 2],
            )
        };
        assert!(full([on(8.0, 0.0)]));
        assert!(!full([on(8.0, 8.0)]));
        assert!(!full([on(8.0, 0.0), on(8.0, 8.0)]));
    }
}
