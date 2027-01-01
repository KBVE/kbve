use std::collections::{BTreeMap, VecDeque};

use kbve_proto::kbve::chuckrpg::v1::{
    ZoneAlly, ZoneAsk, ZoneBand, ZoneBite, ZoneBlow, ZoneClientMessage, ZoneCreature, ZoneFate,
    ZoneFoe, ZoneGate, ZoneInput, ZoneJoin, ZoneLate, ZoneLead, ZoneLies, ZoneLook, ZoneMark,
    ZoneMember, ZoneOwn, ZonePlayer, ZonePose, ZoneSearch, ZoneServerMessage, ZoneSnapshot,
    ZoneStrike, ZoneTable, ZoneThing, ZoneTrade, zone_client_message, zone_server_message,
};
use kbve_proto::kbve::common::v1::{Vec2F, Vec3F};
use prost::Message;
use psx_sim::zone::TELLS;
use psx_sim::{Input, PlayerId, PlayerState, Ride, Zone, ground};

/// A correction under this many metres is float noise, not a misprediction.
pub const CORRECTION_EPSILON: f32 = 0.01;
/// Inputs kept for replay: past these the zone has dropped them as well.
const PENDING: usize = 90;

/// What of the wire this client understands, as `ZoneJoin.knows` has it: from 1, where a thing that is moved is from; from 2, bags and shelves; from 3, the ground; from 4, veins past what is baked; from 5, trade between players; from 6, what each pile is called; from 7, that who is missing from a snapshot may only be far off.
pub const KNOWS: u32 = 7;

/// What the local player's hands are doing, for others to see.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hands {
    pub blows: u32,
    pub step: u32,
    pub guarding: bool,
    pub sheathed: bool,
    pub shots: u32,
    pub drawn: f32,
    /// What else they last did, by its number in `ZoneAct`, and how many.
    pub act: i32,
    pub acts: u32,
    pub hurts: u32,
    pub dead: bool,
    /// How much string is out to their kite, in metres, and whether they tug at it.
    pub string: f32,
    pub tugs: bool,
    /// The spelldb key of the spell last cast, which `drawn` is then of.
    pub spell: u32,
    /// Whether what they raised to fight beside them is on its feet.
    pub minion: bool,
}

impl From<Hands> for ZonePose {
    fn from(h: Hands) -> Self {
        Self {
            blows: h.blows,
            step: h.step,
            guarding: h.guarding,
            sheathed: h.sheathed,
            shots: h.shots,
            drawn: h.drawn,
            act: h.act,
            acts: h.acts,
            hurts: h.hurts,
            dead: h.dead,
            string: h.string,
            tugs: h.tugs,
            spell: h.spell,
            minion: h.minion,
        }
    }
}

/// What a server frame changed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Heard {
    Welcome(PlayerId),
    Snapshot {
        tick: u64,
        correction: f32,
    },
    /// The zone turned the join away, for the `ZoneRefusalKind` given.
    Refused(i32),
    Things,
    /// Of the player's own character, in `owns`.
    Own,
    /// Of the trade the player is in, in `table`.
    Table,
    Nothing,
}

#[derive(Default)]
pub struct Predictor {
    /// Which character is played, if the zone keeps it, and the page's own number.
    pub plays: (Option<u32>, u32),
    /// What the zone understands, 0 until it says so.
    pub knows: u32,
    /// What it was told of that character and has not been read.
    pub owns: Vec<ZoneOwn>,
    /// What lies on the ground, until it is asked for, and whether that is all.
    pub lies: (bool, Vec<ZoneLies>),
    /// The last it was told of a trade with another player.
    pub table: Option<ZoneTable>,
    zone: Zone,
    me: Option<PlayerId>,
    spawned: bool,
    seq: u32,
    pending: VecDeque<Input>,
    /// Those who go with the player, until the next input takes them along.
    band: Option<ZoneBand>,
    others: Vec<ZonePlayer>,
    members: BTreeMap<PlayerId, ZoneMember>,
    /// Rises with each change to `members`.
    changes: u32,
    corrections: u32,
    things: Vec<Thing>,
    /// How each door that has been moved stands, by its number.
    gates: BTreeMap<u32, i32>,
    /// What the zone told of the dungeon, until it is asked for.
    marks: Vec<ZoneMark>,
    /// Whether `marks` begins with all there are.
    anew: bool,
    creatures: Vec<ZoneCreature>,
    /// Bites on the player and their allies, until asked for.
    bites: Vec<ZoneBite>,
    foes: Vec<ZoneFoe>,
    /// What came of fights with foes, until asked for.
    fights: Fights,
}

/// What the zone told of foes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fights {
    /// Whether `fates` are all there are.
    pub anew: bool,
    /// The blows of others.
    pub blows: Vec<ZoneBlow>,
    pub fates: Vec<ZoneFate>,
    /// What this player was too late to take.
    pub late: Vec<ZoneLate>,
}

/// What the zone told of the village's houses.
#[derive(Clone, Debug, PartialEq)]
pub enum Thing {
    /// What follows is all of it, from the houses as they were laid out.
    Anew,
    Changed(ZoneThing),
    /// The answer to the player's own ask of this number.
    Answered(u32, bool),
}

impl Predictor {
    /// `token` is the player's Supabase session; empty to play unsigned.
    pub fn join(
        &mut self,
        name: &str,
        token: &str,
        foot: [f32; 3],
        below: bool,
        look: ZoneLook,
    ) -> Vec<u8> {
        framed(zone_client_message::Message::Join(ZoneJoin {
            character_name: name.into(),
            access_token: token.into(),
            foot: Some(vec3(foot)),
            look: Some(look),
            ground: ground::hash(),
            below,
            slot: self.plays.0,
            page: self.plays.1,
            knows: KNOWS,
        }))
    }

    /// Forgets the zone it was in, to join again; the ground is kept.
    pub fn part(&mut self) {
        if let Some(me) = self.me.take() {
            self.zone.leave(me);
        }
        self.spawned = false;
        self.knows = 0;
        self.pending.clear();
        self.others.clear();
        self.members.clear();
        self.things.clear();
        self.lies = Default::default();
        self.table = None;
        self.gates.clear();
        self.marks.clear();
        self.creatures.clear();
        self.bites.clear();
        self.foes.clear();
        self.fights = Fights::default();
        self.band = None;
        self.changes += 1;
    }

    pub fn band(&mut self, allies: Vec<ZoneAlly>) {
        self.band = Some(ZoneBand { allies });
    }

    pub fn look(look: ZoneLook) -> Vec<u8> {
        framed(zone_client_message::Message::Look(look))
    }

    pub fn ask(ask: ZoneAsk) -> Vec<u8> {
        framed(zone_client_message::Message::Ask(ask))
    }

    /// Tells of a door the player's own page has moved.
    pub fn gate(&mut self, gate: u32, swung: i32) -> Vec<u8> {
        self.gates.insert(gate, swung);
        framed(zone_client_message::Message::Gate(ZoneGate { gate, swung }))
    }

    /// Tells of a thing in the dungeon the player's own page has changed.
    pub fn mark(mark: ZoneMark) -> Vec<u8> {
        framed(zone_client_message::Message::Mark(mark))
    }

    /// What was told of the dungeon since last asked, in order, and whether it
    /// begins with all that is not as it was laid out.
    pub fn marks(&mut self) -> (bool, Vec<ZoneMark>) {
        (
            std::mem::take(&mut self.anew),
            std::mem::take(&mut self.marks),
        )
    }

    /// Tells of a blow of the player's, or of one who goes with them.
    pub fn strike(strike: ZoneStrike) -> Vec<u8> {
        framed(zone_client_message::Message::Strike(strike))
    }

    /// Tells where the foes are that this page moves.
    pub fn lead(foes: Vec<ZoneFoe>) -> Vec<u8> {
        framed(zone_client_message::Message::Lead(ZoneLead { foes }))
    }

    pub fn blow(blow: ZoneBlow) -> Vec<u8> {
        framed(zone_client_message::Message::Blow(blow))
    }

    pub fn search(search: ZoneSearch) -> Vec<u8> {
        framed(zone_client_message::Message::Search(search))
    }

    pub fn trade(trade: ZoneTrade) -> Vec<u8> {
        framed(zone_client_message::Message::Trade(trade))
    }

    pub fn foes(&self) -> &[ZoneFoe] {
        &self.foes
    }

    /// What was told of foes since last asked.
    pub fn fights(&mut self) -> Fights {
        std::mem::take(&mut self.fights)
    }

    pub fn creatures(&self) -> &[ZoneCreature] {
        &self.creatures
    }

    /// The bites on the player and those who go with them since last asked.
    pub fn bites(&mut self) -> Vec<ZoneBite> {
        std::mem::take(&mut self.bites)
    }

    /// 0 for a shut door, or which way it was pushed.
    pub fn swung(&self, gate: u32) -> i32 {
        self.gates.get(&gate).copied().unwrap_or(0)
    }

    /// What was told of the houses since last asked, in order.
    pub fn things(&mut self) -> Vec<Thing> {
        std::mem::take(&mut self.things)
    }

    pub fn me(&self) -> Option<PlayerState> {
        self.zone.state(self.me.filter(|_| self.spawned)?)
    }

    /// Of who is far off no more is known than where they were a second ago at most.
    pub fn others(&self) -> &[ZonePlayer] {
        &self.others
    }

    pub fn members(&self) -> impl Iterator<Item = &ZoneMember> {
        self.members.values()
    }

    pub fn changes(&self) -> u32 {
        self.changes
    }

    pub fn corrections(&self) -> u32 {
        self.corrections
    }

    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    /// Steps the local player one tick and returns the frame that asks the zone
    /// for the same; nothing before the zone has placed it.
    pub fn input(&mut self, asked: Input, hands: Hands) -> Option<Vec<u8>> {
        let me = self.me.filter(|_| self.spawned)?;
        self.seq += 1;
        let input = Input {
            seq: self.seq,
            ..asked
        };
        self.zone.input(me, input);
        self.zone.step();
        self.pending.push_back(input);
        while self.pending.len() > PENDING {
            self.pending.pop_front();
        }
        Some(framed(zone_client_message::Message::Input(ZoneInput {
            seq: input.seq,
            direction: Some(Vec2F {
                x: input.x,
                y: input.z,
            }),
            yaw: input.yaw,
            pitch: input.pitch,
            jump: input.jump,
            ride: input.ride.map(|r| vec3(r.foot)),
            pose: Some(hands.into()),
            band: self.band.take(),
        })))
    }

    pub fn hear(&mut self, frame: &[u8]) -> Heard {
        let Ok(ZoneServerMessage { message: Some(m) }) = ZoneServerMessage::decode(frame) else {
            return Heard::Nothing;
        };
        match m {
            zone_server_message::Message::Welcome(w) => {
                self.me = Some(w.player_id);
                self.knows = w.knows;
                self.meet(w.members);
                self.things = vec![Thing::Anew];
                self.things.extend(w.things.into_iter().map(Thing::Changed));
                self.lies = (true, w.lies);
                self.gates = w.gates.iter().map(|g| (g.gate, g.swung)).collect();
                self.marks = w.marks;
                self.fights = Fights {
                    anew: true,
                    fates: w.fates,
                    ..Fights::default()
                };
                self.anew = true;
                Heard::Welcome(w.player_id)
            }
            zone_server_message::Message::Snapshot(s) => self.snapshot(s),
            zone_server_message::Message::Things(t) => {
                // Those from before the welcome are in what it told of.
                let Some(me) = self.me else {
                    return Heard::Nothing;
                };
                self.things
                    .extend(t.changes.into_iter().map(Thing::Changed));
                self.gates.extend(t.gates.iter().map(|g| (g.gate, g.swung)));
                self.marks.extend(t.marks);
                self.lies.1.extend(t.lies);
                let others = t.blows.into_iter().filter(|b| b.player_id != me);
                self.fights.blows.extend(others);
                self.fights.fates.extend(t.fates);
                let late = t.late.into_iter().filter(|l| l.player_id == me);
                self.fights.late.extend(late);
                self.bites
                    .extend(t.bites.into_iter().filter(|b| b.player_id == me));
                let own = t.answers.into_iter().filter(|a| a.player_id == me);
                self.things
                    .extend(own.map(|a| Thing::Answered(a.number, a.made)));
                Heard::Things
            }
            zone_server_message::Message::Own(own) => {
                self.owns.push(own);
                Heard::Own
            }
            zone_server_message::Message::Table(table) => {
                self.table = Some(table);
                Heard::Table
            }
            zone_server_message::Message::Refusal(r) => Heard::Refused(r.kind),
        }
    }

    fn meet(&mut self, members: Vec<ZoneMember>) {
        for m in members {
            if self.members.get(&m.player_id) != Some(&m) {
                self.members.insert(m.player_id, m);
                self.changes += 1;
            }
        }
    }

    fn snapshot(&mut self, s: ZoneSnapshot) -> Heard {
        self.meet(s.members);
        self.creatures = s.creatures;
        self.foes = s.foes;
        let mut correction = 0.0;
        let known = self.members.len();
        let all = s.tick.is_multiple_of(TELLS);
        if all {
            self.others.clear();
        }
        for p in s.players {
            if Some(p.player_id) == self.me {
                correction = self.reconcile(&state(&p));
                continue;
            }
            let had = (self.others).binary_search_by_key(&p.player_id, |o| o.player_id);
            match (had, p.foot.is_some()) {
                (Ok(i), true) => self.others[i] = p,
                (Err(i), true) => self.others.insert(i, p),
                (had, false) => {
                    self.members.remove(&p.player_id);
                    if let Ok(i) = had {
                        self.others.remove(i);
                    }
                }
            }
        }
        if all {
            let (others, me) = (&self.others, self.me);
            self.members
                .retain(|&id, _| Some(id) == me || others.iter().any(|p| p.player_id == id));
        }
        self.changes += u32::from(self.members.len() != known);
        Heard::Snapshot {
            tick: s.tick,
            correction,
        }
    }

    /// Resets to the zone's word on the local player and replays what it has
    /// not applied yet. Returns how far the prediction was off.
    fn reconcile(&mut self, server: &PlayerState) -> f32 {
        if !self.spawned {
            if server.below {
                self.zone.delve(server.id, server.foot);
            } else {
                self.zone.join(server.id, server.foot);
            }
            self.zone.reset(server);
            self.spawned = true;
            self.seq = self.seq.max(server.ack);
            return 0.0;
        }
        let before = self.zone.state(server.id).map(|s| s.foot);
        while self.pending.front().is_some_and(|i| i.seq <= server.ack) {
            self.pending.pop_front();
        }
        self.zone.reset(server);
        for input in &self.pending {
            self.zone.input(server.id, *input);
            self.zone.step();
        }
        let after = self.zone.state(server.id).map(|s| s.foot);
        let off = match (before, after) {
            (Some(b), Some(a)) => (b[0] - a[0]).hypot(b[1] - a[1]).hypot(b[2] - a[2]),
            _ => 0.0,
        };
        self.corrections += u32::from(off > CORRECTION_EPSILON);
        off
    }
}

fn state(p: &ZonePlayer) -> PlayerState {
    let foot = p.foot.unwrap_or_default();
    PlayerState {
        id: p.player_id,
        foot: [foot.x, foot.y, foot.z],
        yaw: p.yaw,
        pitch: p.pitch,
        rise: p.rise,
        ack: p.ack,
        riding: p.riding,
        below: p.below,
    }
}

pub fn ride(foot: [f32; 3]) -> Option<Ride> {
    Some(Ride { foot })
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3F {
    Vec3F { x, y, z }
}

pub(crate) fn framed(message: zone_client_message::Message) -> Vec<u8> {
    ZoneClientMessage {
        message: Some(message),
    }
    .encode_to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kbve_proto::kbve::chuckrpg::v1::{ZoneThings, ZoneWelcome};

    #[test]
    fn says_what_it_knows_and_hears_what_the_zone_does() {
        let mut p = Predictor::default();
        let joins = p.join("a", "", [0.0; 3], false, ZoneLook::default());
        let Some(zone_client_message::Message::Join(join)) =
            ZoneClientMessage::decode(&joins[..]).unwrap().message
        else {
            panic!("that is no join");
        };
        assert_eq!((join.knows, p.knows), (KNOWS, 0));
        for knows in [KNOWS, 0] {
            let welcome = zone_server_message::Message::Welcome(ZoneWelcome {
                player_id: 1,
                knows,
                ..Default::default()
            });
            let frame = ZoneServerMessage {
                message: Some(welcome),
            };
            p.hear(&frame.encode_to_vec());
            assert_eq!(p.knows, knows);
        }
        let lies = |id| ZoneLies {
            id,
            ..Default::default()
        };
        let mut told = |message| {
            let message = Some(message);
            p.hear(&ZoneServerMessage { message }.encode_to_vec());
            p.lies.clone()
        };
        let things = |id| {
            zone_server_message::Message::Things(ZoneThings {
                lies: vec![lies(id)],
                ..Default::default()
            })
        };
        assert_eq!(told(things(4)), (true, vec![lies(4)]));
        assert_eq!(told(things(5)), (true, vec![lies(4), lies(5)]));
        let anew = zone_server_message::Message::Welcome(ZoneWelcome {
            player_id: 1,
            lies: vec![lies(6)],
            ..Default::default()
        });
        assert_eq!(told(anew), (true, vec![lies(6)]));
        p.knows = KNOWS;
        let table = ZoneTable {
            table: 3,
            ..Default::default()
        };
        let message = Some(zone_server_message::Message::Table(table.clone()));
        let heard = p.hear(&ZoneServerMessage { message }.encode_to_vec());
        assert_eq!((heard, p.table.take()), (Heard::Table, Some(table.clone())));
        p.table = Some(table);
        p.part();
        assert_eq!(p.table, None);
        assert_eq!(p.lies, (false, vec![]));
        assert_eq!(p.knows, 0);
    }

    /// A zone that knows 6 has everyone in full in each snapshot, and has no word for who leaves.
    #[test]
    fn who_leaves_a_zone_that_knows_6_is_gone_within_a_second_and_nobody_else_is() {
        let player = |player_id| ZonePlayer {
            player_id,
            foot: Some(vec3([player_id as f32, 0.0, 0.0])),
            pose: Some(ZonePose::default()),
            ..Default::default()
        };
        let mut p = Predictor::default();
        let mut told = |message| {
            let message = Some(message);
            p.hear(&ZoneServerMessage { message }.encode_to_vec());
            let named: Vec<_> = p.members().map(|m| m.player_id).collect();
            let others: Vec<_> = p.others().iter().map(|o| o.player_id).collect();
            assert!(p.others().iter().all(|o| o.pose.is_some()));
            (named, others)
        };
        let member = |player_id| ZoneMember {
            player_id,
            ..Default::default()
        };
        told(zone_server_message::Message::Welcome(ZoneWelcome {
            player_id: 1,
            knows: KNOWS - 1,
            members: [1, 2, 3].map(member).to_vec(),
            ..Default::default()
        }));
        for tick in (2..=2 * TELLS).step_by(2) {
            let there: &[u32] = if tick < 10 { &[1, 2, 3] } else { &[1, 3] };
            let has = told(zone_server_message::Message::Snapshot(ZoneSnapshot {
                tick,
                players: there.iter().copied().map(player).collect(),
                ..Default::default()
            }));
            if tick < TELLS {
                assert_eq!(has, (vec![1, 2, 3], vec![2, 3]));
            } else {
                assert_eq!(has, (vec![1, 3], vec![3]));
            }
        }
    }
}
