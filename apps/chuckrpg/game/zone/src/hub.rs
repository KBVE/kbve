use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard};

use bytes::Bytes;
use kbve_proto::kbve::chuckrpg::v1::{
    ZoneAlly, ZoneAllyLook, ZoneAnswer, ZoneAsk, ZoneBand, ZoneBite, ZoneBlow, ZoneCreature,
    ZoneCreatureDoes, ZoneCreatureKind, ZoneFate, ZoneFoe, ZoneGate, ZoneInput, ZoneLate, ZoneLead,
    ZoneLook, ZoneMark, ZoneMarkKind, ZoneMember, ZonePlayer, ZonePose, ZoneRefusal,
    ZoneRefusalKind, ZoneSearch, ZoneServerMessage, ZoneSnapshot, ZoneStrike, ZoneTaken,
    ZoneThings, ZoneWelcome, zone_server_message,
};
use kbve_proto::kbve::common::v1::{Vec2F, Vec3F};
use prost::Message;
use psx_sim::creature::{self, Bite, CreatureState, Does};
use psx_sim::dungeon::{Kind, Mark};
use psx_sim::foe::{Blow, Fate, Named, Stood, WHOLE};
use psx_sim::rows::FROST_NOVA_DURATION_MS;
use psx_sim::zone::{Company, DOOR, SEEKS, TICK_HZ};
use psx_sim::{Input, PlayerId, Ride, Zone, ground};

use crate::gates::Gates;
use crate::heaps::{Heaps, Key, Sees, Which};
use crate::live::Afoot;
use crate::saves::now_ms;
use crate::sheet::Place;
use crate::sight::{Frames, Sight};
use crate::sources::Shared;
use crate::things::Things;

/// Seats in the valley.
pub const SEATS: usize = 64;
/// Ticks between snapshots, and between those that name everyone, for a client
/// that missed one.
pub const EVERY: u64 = 2;
pub const NAMES_EVERY: u64 = 4 * TICK_HZ as u64;
/// The longest a blow puts anyone off, seconds: nothing holds them longer than ice.
const DAZES: f32 = FROST_NOVA_DURATION_MS / 1000.0;
/// Which of the wire's messages this zone knows, as `ZoneWelcome.knows`.
pub const KNOWS: u32 = 7;

const WORN: usize = 12;
const REF_CHARS: usize = 48;
/// The most who go with one player, and how far from them one may be told to
/// be, in metres: the page fetches them back from a little less. Two
/// companions, the one they woke, and three raised.
const ALLIES: usize = 6;
const STRAYS: f32 = 60.0;
/// How far apart two who trade may be, in metres.
const REACHES: f32 = 6.0;

/// The valley and who is in it, with no sockets: the tick task owns one.
pub struct Hub {
    zone: Zone,
    last: PlayerId,
    members: BTreeMap<PlayerId, ZoneMember>,
    poses: BTreeMap<PlayerId, ZonePose>,
    bands: BTreeMap<PlayerId, Vec<ZoneAlly>>,
    /// What each foe's hands do, and whether there is a torch in them.
    held: BTreeMap<String, (ZonePose, bool)>,
    changed: BTreeSet<PlayerId>,
    things: Arc<Mutex<Things>>,
    heaps: Arc<Mutex<Heaps>>,
    /// What each was told of what lies on the ground.
    sees: BTreeMap<PlayerId, Sees>,
    sight: Sight,
    gates: Gates,
    /// What has come of the houses and the doors since it was last told.
    news: ZoneThings,
    /// The foes that are as laid out again since last asked.
    cleared: Vec<String>,
    /// By account, whom a place was sought for of late.
    came: HashMap<String, Came>,
    /// When each last struck a foe or was hurt, in ticks.
    fought: BTreeMap<PlayerId, u64>,
}

/// When a place was sought for somebody, where they asked to be, and where they were put.
struct Came {
    tick: u64,
    asked: [f32; 3],
    put: [f32; 3],
}

/// For how many ticks no place is sought again for an account, and how near what it asks for is then the same, metres.
const RESTS: u64 = 10 * TICK_HZ as u64;
const SAME: f32 = 1.0;
/// For how many ticks after a blow one is in a fight, as `HUNTS` in src/fray.ts.
const FIGHTS: u64 = 6 * TICK_HZ as u64;

impl Default for Hub {
    fn default() -> Self {
        Self {
            zone: Zone::peopled(),
            last: 0,
            members: BTreeMap::new(),
            poses: BTreeMap::new(),
            bands: BTreeMap::new(),
            held: BTreeMap::new(),
            changed: BTreeSet::new(),
            things: Arc::default(),
            heaps: Arc::default(),
            sees: BTreeMap::new(),
            sight: Sight::default(),
            gates: Gates::default(),
            news: ZoneThings::default(),
            cleared: Vec::new(),
            came: HashMap::new(),
            fought: BTreeMap::new(),
        }
    }
}

impl Hub {
    /// One whose houses and ground are these.
    pub fn of(things: Arc<Mutex<Things>>, heaps: Arc<Mutex<Heaps>>) -> Self {
        Self {
            things,
            heaps,
            ..Self::default()
        }
    }

    fn things(&self) -> MutexGuard<'_, Things> {
        self.things.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn heaps(&self) -> MutexGuard<'_, Heaps> {
        self.heaps.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn players(&self) -> usize {
        self.zone.len()
    }

    /// Has it be that hour of the first day.
    pub fn wait(&mut self, hour: f64) {
        self.zone.wait(hour);
    }

    pub fn skip(&mut self, tick: u64) {
        self.zone.skip(tick);
    }

    pub fn tick_number(&self) -> u64 {
        self.zone.tick()
    }

    /// Whether as many came in this tick as there is time for.
    pub fn busy(&self) -> bool {
        self.zone.sought() >= SEEKS
    }

    #[cfg(test)]
    pub fn sought(&self) -> usize {
        self.zone.sought()
    }

    /// Seats a player others see as `name`, and what they are told; `None` when
    /// every seat is taken. `whose` is None for one whose character is not kept.
    pub fn join(
        &mut self,
        account: &str,
        whose: Option<Key>,
        name: &str,
        foot: Option<Vec3F>,
        below: bool,
        look: Option<ZoneLook>,
    ) -> Option<(PlayerId, Bytes)> {
        if self.players() >= SEATS {
            return None;
        }
        self.last += 1;
        let id = self.last;
        let foot = foot
            .map(|f| [f.x, f.y, f.z])
            .filter(|f| f.iter().all(|v| v.is_finite()));
        match foot {
            Some(foot) if below => self.zone.delve(id, foot),
            _ => {
                let foot = foot.filter(|f| self.zone.within(f[0], f[2]));
                self.comes(account, id, foot.unwrap_or(DOOR));
            }
        }
        let name = if name.is_empty() {
            format!("wanderer-{id}")
        } else {
            name.into()
        };
        self.members.insert(
            id,
            ZoneMember {
                player_id: id,
                name,
                look: Some(seemly(look.unwrap_or_default())),
            },
        );
        self.changed.insert(id);
        let things = self.things().all();
        let mut sees = Sees::new(id, whose);
        let place = self.place(id).unwrap_or_default();
        let lies = sees.tells(&self.heaps(), &place, &BTreeSet::new(), true, now_ms());
        self.sees.insert(id, sees);
        let welcome = framed(zone_server_message::Message::Welcome(ZoneWelcome {
            player_id: id,
            tick_hz: TICK_HZ,
            tick: self.zone.tick(),
            members: self.members.values().cloned().collect(),
            ground: ground::hash(),
            things,
            gates: self.gates.open(),
            marks: self.zone.marks().into_iter().map(wired).collect(),
            fates: self.zone.fates().into_iter().map(fated).collect(),
            knows: KNOWS,
            lies,
        }));
        Some((id, welcome))
    }

    /// Puts a player at `asked` or near by. That may take long to find, so it is sought but once in a while for each account, however often it joins.
    fn comes(&mut self, account: &str, id: PlayerId, asked: [f32; 3]) {
        let tick = self.zone.tick();
        self.came.retain(|_, c| tick < c.tick + RESTS);
        if let Some(came) = self.came.get(account) {
            let same = (0..3).all(|k| (came.asked[k] - asked[k]).abs() < SAME);
            let at = if same { came.put } else { asked };
            return self.zone.join_unsought(id, at, came.put);
        }
        self.zone.join(id, asked);
        if !account.is_empty()
            && let Some(at) = self.zone.state(id)
        {
            let put = at.foot;
            self.came.insert(account.into(), Came { tick, asked, put });
        }
    }

    pub fn leave(&mut self, id: PlayerId) {
        self.zone.leave(id);
        self.sight.leaves(id);
        self.members.remove(&id);
        self.poses.remove(&id);
        self.fought.remove(&id);
        self.bands.remove(&id);
        if let Some(sees) = self.sees.remove(&id)
            && let Some(whose) = sees.whose()
        {
            self.heaps().leaves(id, whose);
        }
        self.changed.remove(&id);
    }

    pub fn afoot(&self, id: PlayerId) -> Afoot {
        let place = self.place(id);
        let allies = place.map_or_else(Vec::new, |at| self.near(id, at.foot));
        let foot = |a: ZoneAlly| a.foot.map(|f| [f.x, f.y, f.z]);
        Afoot {
            player: id,
            place,
            allies: allies.into_iter().filter_map(foot).collect(),
            hours: self.hours(),
            down: self.poses.get(&id).is_some_and(|p| p.dead),
            fights: (self.fought.get(&id)).is_some_and(|at| self.zone.tick() < at + FIGHTS),
        }
    }

    /// What a player is to be told of the ground: those heaps in any case and, if there is `room`, what is
    /// new to them.
    pub fn lies(&mut self, id: PlayerId, named: &BTreeSet<Which>, room: bool) -> Option<Bytes> {
        let place = self.place(id)?;
        let sees = self.sees.get_mut(&id)?;
        let heaps = self.heaps.lock().unwrap_or_else(|e| e.into_inner());
        let lies = sees.tells(&heaps, &place, named, room, now_ms());
        let news = ZoneThings {
            lies,
            ..Default::default()
        };
        (!news.lies.is_empty()).then(|| framed(zone_server_message::Message::Things(news)))
    }

    /// Whether two are near enough to trade, and alive.
    pub fn beside(&self, one: PlayerId, other: PlayerId) -> bool {
        let dead = |id| self.poses.get(&id).is_some_and(|p| p.dead);
        let Some((a, b)) = self.place(one).zip(self.place(other)) else {
            return false;
        };
        let [x, y, z] = [0, 1, 2].map(|k| a.foot[k] - b.foot[k]);
        a.below == b.below && x.hypot(y).hypot(z) <= REACHES && !dead(one) && !dead(other)
    }

    pub fn place(&self, id: PlayerId) -> Option<Place> {
        let at = self.zone.state(id)?;
        Some(Place {
            foot: at.foot,
            yaw: at.yaw,
            below: at.below,
        })
    }

    pub fn input(&mut self, id: PlayerId, i: &ZoneInput) {
        let direction = i.direction.unwrap_or_default();
        self.zone.input(
            id,
            Input {
                seq: i.seq,
                x: direction.x,
                z: direction.y,
                yaw: i.yaw,
                pitch: i.pitch,
                jump: i.jump,
                ride: i.ride.map(|f| Ride {
                    foot: [f.x, f.y, f.z],
                }),
            },
        );
        if self.members.contains_key(&id) {
            let pose = sound(i.pose.unwrap_or_default());
            let was = self.poses.insert(id, pose);
            if was.is_some_and(|w| w.hurts != pose.hurts) {
                self.fought.insert(id, self.zone.tick());
            }
            if let Some(band) = &i.band {
                self.bands.insert(id, whole(band));
            }
            self.company(id);
        }
    }

    /// Tells the zone whom of a player's its creatures may go for.
    fn company(&mut self, id: PlayerId) {
        let Some(at) = self.zone.state(id).filter(|s| !s.below) else {
            return;
        };
        let down = self.poses.get(&id).is_some_and(|p| p.dead);
        let allies = self
            .near(id, at.foot)
            .iter()
            .filter(|a| !a.riding)
            .filter_map(|a| a.foot.map(|f| (a.number, [f.x, f.y, f.z])))
            .collect();
        self.zone.company(id, Company { down, allies });
    }

    pub fn strike(&mut self, id: PlayerId, s: &ZoneStrike) {
        self.zone.strike(id, s.creature_id, s.harm, s.shakes);
    }

    pub fn lead(&mut self, id: PlayerId, lead: ZoneLead) {
        let mut hands = BTreeMap::new();
        let told = lead
            .foes
            .into_iter()
            .filter_map(|f| {
                let foot = f.foot?;
                let pose = sound(f.pose.unwrap_or_default());
                hands.insert(f.id.clone(), (pose, f.torch));
                let name = Named {
                    id: f.id,
                    kind: Some(f.kind).filter(|k| is_ref(k)).unwrap_or_default(),
                };
                let at = Stood {
                    foot: [foot.x, foot.y, foot.z],
                    yaw: f.yaw,
                    pitch: f.pitch,
                    below: f.below,
                };
                Some((name, at))
            })
            .collect();
        for foe in self.zone.lead(id, told) {
            if let Some(does) = hands.remove(&foe) {
                self.held.insert(foe, does);
            }
        }
    }

    pub fn blow(&mut self, id: PlayerId, mut blow: ZoneBlow) {
        let way = blow.way.unwrap_or_default();
        if ![way.x, way.y, blow.dazes].iter().all(|v| v.is_finite()) {
            return;
        }
        let lands = self.zone.hit(
            id,
            &Blow {
                foe: blow.foe.clone(),
                limb: blow.limb as usize,
                harm: blow.harm,
                gone: blow.gone,
            },
        );
        if lands {
            self.fought.insert(id, self.zone.tick());
            blow.player_id = id;
            blow.dazes = blow.dazes.clamp(0.0, DAZES);
            self.news.blows.push(blow);
        }
    }

    /// Returns whether they were the first to have it.
    pub fn search(&mut self, id: PlayerId, search: &ZoneSearch) -> bool {
        let Some(takes) = search.takes.as_ref().filter(|t| is_ref(&t.r#ref)) else {
            return false;
        };
        let what = (takes.r#ref.as_str(), takes.count, search.had);
        let first = self.zone.search(id, &search.foe, what);
        if !first {
            self.news.late.push(ZoneLate {
                player_id: id,
                foe: search.foe.clone(),
                takes: Some(takes.clone()),
            });
        }
        first
    }

    /// Has what is gone from the sources be so for those who look: `shared` of the foes, and those
    /// long left alone full again.
    pub fn tends(&mut self, shared: &mut Shared, now_ms: i64) {
        for foe in std::mem::take(&mut self.cleared) {
            if shared.clears(&foe, now_ms) {
                self.zone.fill(&foe);
            }
        }
        for (id, blows, left) in shared.broken(now_ms) {
            for was in [(Kind::Worked, 1), (Kind::Blows, blows)] {
                let told = self.zone.recall(&id, was, left);
                self.news.marks.extend(told.map(wired));
            }
        }
        if self.zone.tick().is_multiple_of(TICK_HZ.into()) {
            shared.struck(|id| self.zone.blows(id));
            let blocks = self.zone.blocks();
            for foe in shared.tends(&blocks, |foe| self.zone.rests(foe), now_ms) {
                self.zone.fill(&foe);
            }
        }
        for (foe, gone) in shared.news() {
            self.zone.strip(&foe, gone);
        }
    }

    /// How many hours it is since the valley's first midnight.
    pub fn hours(&self) -> f64 {
        self.zone.hours()
    }

    fn near(&self, id: PlayerId, [x, _, z]: [f32; 3]) -> Vec<ZoneAlly> {
        let band = self.bands.get(&id).map_or(&[][..], Vec::as_slice);
        band.iter()
            .filter(|a| a.foot.is_some_and(|f| (f.x - x).hypot(f.z - z) <= STRAYS))
            .copied()
            .collect()
    }

    pub fn ask(&mut self, id: PlayerId, ask: &ZoneAsk) {
        let Some(at) = self.zone.state(id) else {
            return;
        };
        let made = if let Some(told) = self.zone.claim(id, &ask.house) {
            self.news.marks.extend(told.map(wired));
            true
        } else if at.below {
            false
        } else {
            let change = self.things().ask(at.foot, now_ms(), ask);
            let made = change.is_some();
            self.news.changes.extend(change);
            made
        };
        self.news.answers.push(ZoneAnswer {
            player_id: id,
            number: ask.number,
            made,
        });
    }

    /// Refuses one who is to take from the houses by a deed. Returns whether that is what they ask.
    pub fn denies(&mut self, id: PlayerId, ask: &ZoneAsk) -> bool {
        let house = self.things().has(&ask.house);
        if house {
            self.news.answers.push(ZoneAnswer {
                player_id: id,
                number: ask.number,
                made: false,
            });
        }
        house
    }

    pub fn gate(&mut self, id: PlayerId, gate: &ZoneGate) {
        if let Some(at) = self.zone.state(id).filter(|s| !s.below) {
            self.news.gates.extend(self.gates.swing(at.foot, gate));
        }
    }

    pub fn mark(&mut self, id: PlayerId, mark: ZoneMark) {
        if let Some(mark) = read(mark) {
            let told = self.zone.mark(id, mark);
            self.news.marks.extend(told.map(wired));
        }
    }

    /// What everyone is to be told of the houses, the doors and the dungeon, if anything has changed.
    /// Unlike a snapshot it is told once, so nobody may miss it.
    pub fn news(&mut self) -> Option<Bytes> {
        let tick = self.zone.tick();
        if tick.is_multiple_of(TICK_HZ.into()) {
            self.heaps().ages(now_ms());
            let back = self.things().back(now_ms());
            self.news.changes.extend(back);
        }
        let told = self.things().news();
        self.news.changes.extend(told);
        self.news
            .marks
            .extend(self.zone.faded().into_iter().map(wired));
        self.news
            .bites
            .extend(self.zone.bites().into_iter().map(bitten));
        for fate in self.zone.fated() {
            if fate.was.as_ref().is_none_or(|w| w.dead) {
                self.held.remove(&fate.id);
            }
            if fate.was.is_none() {
                self.cleared.push(fate.id.clone());
            }
            self.news.fates.push(fated(fate));
        }
        let news = std::mem::take(&mut self.news);
        (news != ZoneThings::default()).then(|| framed(zone_server_message::Message::Things(news)))
    }

    pub fn look(&mut self, id: PlayerId, look: ZoneLook) {
        let look = Some(seemly(look));
        if let Some(m) = self.members.get_mut(&id)
            && m.look != look
        {
            m.look = look;
            self.changed.insert(id);
        }
    }

    /// Steps the zone once; the snapshot to send each player, on the ticks that
    /// have one.
    pub fn tick(&mut self) -> Option<Frames> {
        self.zone.step();
        let tick = self.zone.tick();
        if !tick.is_multiple_of(EVERY) {
            return None;
        }
        let players = self
            .zone
            .snapshot()
            .into_iter()
            .map(|s| ZonePlayer {
                player_id: s.id,
                foot: Some(Vec3F {
                    x: s.foot[0],
                    y: s.foot[1],
                    z: s.foot[2],
                }),
                yaw: s.yaw,
                pitch: s.pitch,
                rise: s.rise,
                ack: s.ack,
                riding: s.riding,
                // None is for who is only a dot.
                pose: Some(self.poses.get(&s.id).copied().unwrap_or_default()),
                allies: self.near(s.id, s.foot),
                below: s.below,
            })
            .collect();
        let foes = self
            .zone
            .foes()
            .into_iter()
            .map(|f| {
                let (pose, torch) = self.held.get(&f.id).copied().unwrap_or_default();
                let [x, y, z] = f.at.foot;
                ZoneFoe {
                    id: f.id,
                    kind: f.kind,
                    led_by: f.led_by.unwrap_or(0),
                    foot: Some(Vec3F { x, y, z }),
                    yaw: f.at.yaw,
                    pitch: f.at.pitch,
                    pose: Some(pose),
                    torch,
                    below: f.at.below,
                }
            })
            .collect();
        let changed = std::mem::take(&mut self.changed);
        let members = self
            .members
            .values()
            .filter(|m| tick.is_multiple_of(NAMES_EVERY) || changed.contains(&m.player_id))
            .cloned()
            .collect();
        let creatures = self.zone.creatures().into_iter().map(seen).collect();
        Some(self.sight.frames(ZoneSnapshot {
            tick,
            players,
            members,
            creatures,
            foes,
        }))
    }
}

fn seen(c: CreatureState) -> ZoneCreature {
    let kind = match c.kind {
        creature::Kind::Wolf => ZoneCreatureKind::Wolf,
        creature::Kind::Villager => ZoneCreatureKind::Villager,
    };
    let does = match c.does {
        Does::Idle => ZoneCreatureDoes::Idle,
        Does::Walk => ZoneCreatureDoes::Walk,
        Does::Rest => ZoneCreatureDoes::Rest,
        Does::Howl => ZoneCreatureDoes::Howl,
        Does::Hunt => ZoneCreatureDoes::Hunt,
        Does::Bite => ZoneCreatureDoes::Bite,
        Does::Leap => ZoneCreatureDoes::Leap,
        Does::Shaken => ZoneCreatureDoes::Shaken,
        Does::Home => ZoneCreatureDoes::Home,
        Does::Dead => ZoneCreatureDoes::Dead,
        Does::Down => ZoneCreatureDoes::Down,
        Does::Abed => ZoneCreatureDoes::Abed,
    };
    let [x, y, z] = c.foot;
    ZoneCreature {
        creature_id: c.id,
        kind: kind.into(),
        foot: Some(Vec3F { x, y, z }),
        yaw: c.yaw,
        left: c.left,
        does: does.into(),
        begun: c.begun,
        after: c.after.map_or(0, |q| q.player),
    }
}

fn fated(f: Fate) -> ZoneFate {
    let Some(was) = f.was else {
        return ZoneFate {
            foe: f.id,
            forgotten: true,
            ..Default::default()
        };
    };
    let whole = was.limbs.health == WHOLE;
    ZoneFate {
        foe: f.id,
        forgotten: false,
        gone: was.limbs.gone,
        health: if whole {
            Vec::new()
        } else {
            was.limbs.health.to_vec()
        },
        dead: was.dead,
        taken: was
            .taken
            .into_iter()
            .map(|(r#ref, count)| ZoneTaken { r#ref, count })
            .collect(),
    }
}

fn bitten(b: Bite) -> ZoneBite {
    let [x, y] = b.way;
    ZoneBite {
        creature_id: b.by,
        player_id: b.who.player,
        ally: b.who.ally,
        harm: b.harm,
        way: Some(Vec2F { x, y }),
    }
}

fn read(m: ZoneMark) -> Option<Mark> {
    let kind = match m.kind() {
        ZoneMarkKind::Blows => Kind::Blows,
        ZoneMarkKind::Door => Kind::Door,
        ZoneMarkKind::Taken => Kind::Taken,
        ZoneMarkKind::Worked => Kind::Worked,
        ZoneMarkKind::Hung => Kind::Hung,
        ZoneMarkKind::Unspecified => return None,
    };
    Some(Mark {
        id: m.id,
        kind,
        value: m.value,
        at: m.at.map(|f| [f.x, f.y, f.z]),
    })
}

fn wired(m: Mark) -> ZoneMark {
    let kind = match m.kind {
        Kind::Blows => ZoneMarkKind::Blows,
        Kind::Door => ZoneMarkKind::Door,
        Kind::Taken => ZoneMarkKind::Taken,
        Kind::Worked => ZoneMarkKind::Worked,
        Kind::Hung => ZoneMarkKind::Hung,
    };
    ZoneMark {
        id: m.id,
        kind: kind.into(),
        value: m.value,
        at: m.at.map(|[x, y, z]| Vec3F { x, y, z }),
    }
}

/// The most string a kite has, in metres, as `STRINGS` of the page's `kite.ts`.
const STRING: f32 = 45.0;

fn sound(pose: ZonePose) -> ZonePose {
    ZonePose {
        string: Some(pose.string)
            .filter(|s| s.is_finite())
            .map_or(0.0, |s| s.clamp(0.0, STRING)),
        drawn: Some(pose.drawn)
            .filter(|d| d.is_finite())
            .map_or(0.0, |d| d.clamp(0.0, 1.0)),
        ..pose
    }
}

/// Those of a band who are somewhere, each once.
fn whole(band: &ZoneBand) -> Vec<ZoneAlly> {
    let mut all: Vec<ZoneAlly> = Vec::with_capacity(ALLIES);
    for a in &band.allies {
        let Some(f) = a.foot else { continue };
        let placed = [f.x, f.y, f.z, a.yaw].iter().all(|v| v.is_finite());
        if all.len() < ALLIES && placed && all.iter().all(|o| o.number != a.number) {
            all.push(ZoneAlly {
                pose: a.pose.map(sound),
                ..*a
            });
        }
    }
    all
}

pub(crate) fn is_ref(r: &str) -> bool {
    r.len() <= REF_CHARS
        && r.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn refs(all: Vec<String>) -> Vec<String> {
    all.into_iter()
        .filter(|r| !r.is_empty() && is_ref(r))
        .take(WORN)
        .collect()
}

/// A look with nothing in it but what could be itemdb refs.
fn seemly(look: ZoneLook) -> ZoneLook {
    let one = |r: String| Some(r).filter(|r| is_ref(r)).unwrap_or_default();
    ZoneLook {
        worn: refs(look.worn),
        held: one(look.held),
        allies: look
            .allies
            .into_iter()
            .take(ALLIES)
            .map(|a| ZoneAllyLook {
                kind: one(a.kind),
                worn: refs(a.worn),
                held: one(a.held),
                ..a
            })
            .collect(),
    }
}

pub fn refusal(kind: ZoneRefusalKind) -> Bytes {
    framed(zone_server_message::Message::Refusal(ZoneRefusal {
        kind: kind.into(),
    }))
}

pub(crate) fn framed(message: zone_server_message::Message) -> Bytes {
    ZoneServerMessage {
        message: Some(message),
    }
    .encode_to_vec()
    .into()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use psx_sim::zone::ROOM;

    /// In the merchants' house, where it takes as long as it may to tell whether one is shut in.
    pub const SHUT_IN: Vec3F = Vec3F {
        x: 4.913,
        y: 5.0,
        z: 70.313,
    };

    #[test]
    fn a_place_is_sought_for_an_account_once_in_a_while_however_often_it_joins() {
        let mut hub = Hub::default();
        let shut_in = Some(SHUT_IN);
        let joins = |hub: &mut Hub, account: &str, foot| {
            let before = hub.sought();
            let (id, _) = hub.join(account, None, "", foot, false, None).unwrap();
            let foot = hub.zone.state(id).unwrap().foot;
            hub.leave(id);
            (foot, hub.sought() - before)
        };
        let (put, first) = joins(&mut hub, "ann", shut_in);
        assert!(first > ROOM);
        for _ in 0..20 {
            assert_eq!(joins(&mut hub, "ann", shut_in), (put, ROOM));
        }
        // Who has gone on since is not brought back.
        let green = Vec3F {
            x: 12.0,
            y: 0.0,
            z: 40.0,
        };
        let (foot, steps) = joins(&mut hub, "ann", Some(green));
        assert_eq!((foot[0], foot[2], steps), (green.x, green.z, ROOM));
        assert_eq!(joins(&mut hub, "bob", shut_in), (put, first));
        assert_eq!(hub.came.len(), 2);
        for _ in 0..RESTS {
            hub.tick();
        }
        assert_eq!(joins(&mut hub, "eve", shut_in), (put, first));
        assert_eq!(hub.came.len(), 1);
        assert_eq!(joins(&mut hub, "ann", shut_in), (put, first));
    }

    #[test]
    fn a_look_keeps_only_what_could_be_items() {
        let look = seemly(ZoneLook {
            worn: ["blue-dress", "", "<b>", "a\tb", &"x".repeat(99)]
                .map(String::from)
                .into_iter()
                .chain((0..40).map(|i| format!("cloak-{i}")))
                .collect(),
            held: "Sword!".into(),
            allies: vec![
                ZoneAllyLook {
                    kind: "<i>".into(),
                    held: "iron-sword".into(),
                    ..Default::default()
                };
                9
            ],
        });
        assert_eq!(look.worn[0], "blue-dress");
        assert_eq!(look.worn[1], "cloak-0");
        assert_eq!((look.worn.len(), look.held.as_str()), (WORN, ""));
        assert_eq!(look.allies.len(), ALLIES);
        assert_eq!(
            (look.allies[0].kind.as_str(), look.allies[0].held.as_str()),
            ("", "iron-sword")
        );
    }

    #[test]
    fn a_band_is_told_of_only_where_it_could_be() {
        let mut hub = Hub::default();
        let (id, _) = hub.join("", None, "", None, false, None).unwrap();
        let ally = |number, x: f32| ZoneAlly {
            number,
            foot: Some(Vec3F {
                x,
                y: 0.0,
                z: DOOR[2],
            }),
            pose: Some(ZonePose {
                drawn: f32::NAN,
                string: 900.0,
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut band = |allies| {
            hub.input(
                id,
                &ZoneInput {
                    band: Some(ZoneBand { allies }),
                    ..Default::default()
                },
            );
            hub.near(id, DOOR)
                .iter()
                .map(|a| (a.number, a.pose.unwrap()))
                .map(|(n, p)| (n, p.drawn, p.string))
                .collect::<Vec<_>>()
        };
        let x = DOOR[0];
        assert_eq!(
            band(vec![ally(1, x), ally(1, x), ally(2, x + 99.0)]),
            [(1, 0.0, STRING)]
        );
        assert_eq!(band(vec![ally(1, f32::NAN), ZoneAlly::default()]), []);
        assert_eq!(band((0..9).map(|n| ally(n, x)).collect()).len(), ALLIES);
        hub.input(id, &ZoneInput::default());
        assert_eq!(hub.near(id, DOOR).len(), ALLIES);
    }

    #[test]
    fn a_full_valley_seats_nobody_until_someone_leaves() {
        let mut hub = Hub::default();
        let ids: Vec<_> = (0..SEATS)
            .map(|_| hub.join("", None, "", None, false, None).unwrap().0)
            .collect();
        assert!(hub.join("", None, "", None, false, None).is_none());
        hub.leave(ids[3]);
        assert!(hub.join("", None, "", None, false, None).is_some());
    }

    #[test]
    fn two_are_beside_each_other_near_by_alive_and_in_one_place() {
        let mut hub = Hub::default();
        let mut at = |x: f32, below| {
            let foot = Vec3F {
                x: DOOR[0] + x,
                y: 0.0,
                z: DOOR[2],
            };
            let joined = hub.join("", None, "", Some(foot), below, None);
            joined.unwrap().0
        };
        let [ann, bob, far] = [at(0.0, false), at(2.0, false), at(12.0, false)];
        let [below, by] = [at(0.0, true), at(2.0, true)];
        assert!(hub.beside(ann, bob) && hub.beside(bob, ann) && hub.beside(below, by));
        assert!(!hub.beside(ann, far) && !hub.beside(ann, below));
        let dead = ZoneInput {
            pose: Some(ZonePose {
                dead: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        hub.input(bob, &dead);
        assert!(!hub.beside(ann, bob) && !hub.beside(bob, ann));
        hub.leave(bob);
        assert!(!hub.beside(ann, bob));
    }
}
