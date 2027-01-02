use kbve_proto::kbve::chuckrpg::v1::{
    ZoneAlly, ZoneAllyLook, ZoneAsk, ZoneBlow, ZoneChange, ZoneDeed, ZoneFoe, ZoneHave, ZoneHeap,
    ZoneLook, ZoneLoose, ZoneLying, ZoneMark, ZoneMarkKind, ZonePile, ZonePlace, ZonePose, ZonePut,
    ZoneSearch, ZoneShelf, ZoneSkill, ZoneSource, ZoneStrike, ZoneTaken, ZoneTrade, ZoneVitals,
    zone_ask, zone_client_message, zone_place, zone_shelf, zone_thing,
};
use kbve_proto::kbve::common::v1::{Vec2F, Vec3F};
use kbve_proto::kbve::item::v1::HeldItem;
use psx_sim::Input;
use wasm_bindgen::prelude::*;

use crate::predict::{Hands, Heard, Predictor, Thing, framed, ride};

#[wasm_bindgen]
#[derive(Default)]
pub struct ZoneClient {
    inner: Predictor,
}

fn look(worn: Vec<String>, held: String, allies: Vec<String>) -> ZoneLook {
    ZoneLook {
        worn,
        held,
        allies: allies.iter().filter_map(|a| ally(a)).collect(),
    }
}

/// One ally's number, body, what they have lost, hold and wear, tab between
/// them and commas in the last.
fn ally(line: &str) -> Option<ZoneAllyLook> {
    let mut parts = line.split('\t');
    let mut next = || parts.next();
    Some(ZoneAllyLook {
        number: next()?.parse().ok()?,
        kind: next()?.into(),
        gone: next()?.parse().ok()?,
        held: next()?.into(),
        worn: refs(next()?),
    })
}

/// Where a deed is from or to, tab between its parts: `source` with a
/// `ZoneSourceKind` and an id, `bag` with a name, `take` with a house and a
/// thing, `put` with a house, what it is put into, the slot and the ref, or
/// `lying` with a heap, or 0 and the page and deed that laid it, and a number.
/// What cannot be read is a place of no kind, which the zone refuses.
fn place(line: &str) -> Option<ZonePlace> {
    if line.is_empty() {
        return None;
    }
    let parts: Vec<_> = line.split('\t').collect();
    let shelf = |house: &str, at| {
        let house = house.into();
        zone_place::Place::Shelf(ZoneShelf {
            house,
            at: Some(at),
        })
    };
    let place = match parts[..] {
        ["source", kind, id] => kind.parse().ok().map(|kind| {
            let id = id.into();
            zone_place::Place::Source(ZoneSource { kind, id })
        }),
        ["lying", heap, page, seq, number] => (|| {
            Some(zone_place::Place::Lying(ZoneLying {
                heap: heap.parse().ok()?,
                page: page.parse().ok()?,
                seq: seq.parse().ok()?,
                number: number.parse().ok()?,
            }))
        })(),
        ["bag", name] => Some(zone_place::Place::Bag(name.into())),
        ["take", house, id] => id
            .parse()
            .ok()
            .map(|id| shelf(house, zone_shelf::At::Take(id))),
        ["put", house, into, slot, r#ref] => {
            into.parse()
                .ok()
                .zip(slot.parse().ok())
                .map(|(into, slot)| {
                    let r#ref = r#ref.into();
                    shelf(house, zone_shelf::At::Put(ZonePut { into, slot, r#ref }))
                })
        }
        _ => None,
    };
    Some(ZonePlace { place })
}

/// `ref:count:wear:print:sigil`, with its place among others like it, from 0.
fn one((i, one): (usize, &str)) -> Option<ZoneLoose> {
    let [r#ref, count, wear, print, sigil] = one.split(':').collect::<Vec<_>>().try_into().ok()?;
    Some(ZoneLoose {
        number: u32::try_from(i).ok()? + 1,
        item: Some(HeldItem {
            item_ref: r#ref.into(),
            count: count.parse().ok()?,
            wear: wear.parse().ok()?,
            ..Default::default()
        }),
        print: match print {
            "" => None,
            n => Some(n.parse().ok()?),
        },
        sigil: sigil.into(),
    })
}

/// `below, x, y, z, ref:count:wear:print:sigil;...` by tabs. What cannot be read is a heap of nothing, which the zone refuses.
fn heap(line: &str) -> Option<ZoneHeap> {
    if line.is_empty() {
        return None;
    }
    let read = || {
        let [below, x, y, z, items] = line.split('\t').collect::<Vec<_>>().try_into().ok()?;
        Some(ZoneHeap {
            at: Some(Vec3F {
                x: x.parse().ok()?,
                y: y.parse().ok()?,
                z: z.parse().ok()?,
            }),
            below: below == "1",
            items: items
                .split(';')
                .enumerate()
                .map(one)
                .collect::<Option<_>>()?,
        })
    };
    Some(read().unwrap_or_default())
}

/// `page.number>ref:count:wear:print:sigil;...` with `|` between. What cannot be read is a pile of nothing, which the zone refuses.
fn piles(line: &str) -> Vec<ZonePile> {
    let read = |pile: &str| {
        let (name, items) = pile.split_once('>')?;
        let (page, number) = name.split_once('.')?;
        Some(ZonePile {
            page: page.parse().ok()?,
            number: number.parse().ok()?,
            items: (items.split(';').enumerate())
                .map(one)
                .collect::<Option<_>>()?,
        })
    };
    let all = line.split('|').filter(|p| !p.is_empty());
    all.map(|p| read(p).unwrap_or_default()).collect()
}

/// As `one` reads it.
fn loose(of: &ZoneLoose) -> String {
    let item = of.item.clone().unwrap_or_default();
    let print = of.print.map_or(String::new(), |n| n.to_string());
    let (r#ref, count, wear) = (item.item_ref, item.count, item.wear);
    format!("{ref}:{count}:{wear}:{print}:{}", of.sigil)
}

fn refs(all: &str) -> Vec<String> {
    all.split(',')
        .filter(|r| !r.is_empty())
        .map(Into::into)
        .collect()
}

/// How wide one ally is in `band`.
const ALLY: usize = 10;
/// And one of the foes.
const FOE: usize = 12;

fn seen(
    id: u32,
    number: u32,
    foot: Option<Vec3F>,
    [yaw, pitch]: [f32; 2],
    [air, riding, below]: [bool; 3],
    pose: Option<ZonePose>,
) -> [f64; 25] {
    let whole = pose.is_some();
    let (foot, pose) = (foot.unwrap_or_default(), pose.unwrap_or_default());
    [
        id.into(),
        number.into(),
        foot.x.into(),
        foot.y.into(),
        foot.z.into(),
        yaw.into(),
        pitch.into(),
        u8::from(air).into(),
        u8::from(riding).into(),
        pose.blows.into(),
        pose.step.into(),
        u8::from(pose.guarding).into(),
        u8::from(pose.sheathed).into(),
        pose.shots.into(),
        pose.drawn.into(),
        pose.act.into(),
        pose.acts.into(),
        pose.hurts.into(),
        u8::from(pose.dead).into(),
        u8::from(below).into(),
        pose.string.into(),
        u8::from(pose.tugs).into(),
        pose.spell.into(),
        u8::from(pose.minion).into(),
        u8::from(whole).into(),
    ]
}

/// What the player's hands do: `[blows, step, guarding, sheathed, shots, drawn,
/// act, acts, hurts, dead, string, tugs, spell, minion]`.
fn hands(all: &[f64]) -> Hands {
    let at = |i: usize| all.get(i).copied().unwrap_or(0.0);
    Hands {
        blows: at(0) as u32,
        step: at(1) as u32,
        guarding: at(2) != 0.0,
        sheathed: at(3) != 0.0,
        shots: at(4) as u32,
        drawn: at(5) as f32,
        act: at(6) as i32,
        acts: at(7) as u32,
        hurts: at(8) as u32,
        dead: at(9) != 0.0,
        string: at(10) as f32,
        tugs: at(11) != 0.0,
        spell: at(12) as u32,
        minion: at(13) != 0.0,
    }
}

#[wasm_bindgen]
impl ZoneClient {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn join(
        &mut self,
        name: &str,
        token: &str,
        x: f32,
        y: f32,
        z: f32,
        below: bool,
        worn: Vec<String>,
        held: String,
        allies: Vec<String>,
    ) -> Vec<u8> {
        self.inner
            .join(name, token, [x, y, z], below, look(worn, held, allies))
    }

    /// Which character the next join is for, none below 0, and the page's number.
    pub fn plays(&mut self, slot: i32, page: u32) {
        self.inner.plays = (u32::try_from(slot).ok(), page);
    }

    /// `kind` is a `ZoneDeedKind`; `page` is 0 for the one that joined; `from` and `to` are as `place` reads them, `laid` as `heap` does and `piled` as `piles` does.
    #[allow(clippy::too_many_arguments)]
    pub fn deed(
        &self,
        page: u32,
        seq: u32,
        kind: i32,
        by: String,
        refs: Vec<String>,
        changes: &[i32],
        skills: Vec<String>,
        xp: &[u32],
        from: &str,
        to: &str,
        laid: &str,
        piled: &str,
    ) -> Vec<u8> {
        framed(zone_client_message::Message::Deed(ZoneDeed {
            seq,
            kind,
            by,
            changes: refs
                .into_iter()
                .zip(changes)
                .map(|(r#ref, &by)| ZoneChange { r#ref, by })
                .collect(),
            learnt: skills
                .into_iter()
                .zip(xp)
                .map(|(skill, &xp)| ZoneSkill { skill, xp })
                .collect(),
            page,
            from: place(from),
            to: place(to),
            heap: heap(laid),
            piles: piles(piled),
        }))
    }

    /// What the zone understands, as `KNOWS`; 0 until it says so.
    pub fn knows(&self) -> u32 {
        self.inner.knows
    }

    pub fn vitals(&self, health: f32, energy: f32, mana: f32) -> Vec<u8> {
        framed(zone_client_message::Message::Vitals(ZoneVitals {
            health,
            energy,
            mana,
        }))
    }

    /// What was told of the player's own character since: page, ack, those
    /// refused, kept and when, and with a sheet what they have, their skills and
    /// their vitals and bags; tab between them, commas within, colons before
    /// numbers, and of the bags semicolons between and `=` after each name; then
    /// what they took off the ground, as `loose` has it; and last the trades that
    /// were struck, oldest first, as `table>gave>got` with `|` between, both as `trade` has them,
    /// and what lies for them alone as `piles` reads it.
    pub fn owns(&mut self) -> Vec<String> {
        fn list(all: impl Iterator<Item = String>) -> String {
            all.collect::<Vec<_>>().join(",")
        }
        std::mem::take(&mut self.inner.owns)
            .into_iter()
            .map(|o| {
                let refused = list(o.refused.iter().map(u32::to_string));
                let head = format!(
                    "{}\t{}\t{refused}\t{}\t{}",
                    o.page, o.ack, o.kept, o.kept_ms
                );
                let Some(sheet) = o.sheet else { return head };
                let had =
                    |all: &[ZoneHave]| list(all.iter().map(|h| format!("{}:{}", h.r#ref, h.count)));
                let have = had(&sheet.have);
                let bags: Vec<_> = (sheet.bags.iter())
                    .map(|b| format!("{}={}", b.name, had(&b.have)))
                    .collect();
                let skills = list(sheet.skills.iter().map(|s| format!("{}:{}", s.skill, s.xp)));
                let vitals = sheet.vitals.map_or(String::new(), |v| {
                    format!("{},{},{}", v.health, v.energy, v.mana)
                });
                let taken = list(sheet.taken.iter().map(loose));
                let all = |all: &[ZoneLoose]| all.iter().map(loose).collect::<Vec<_>>().join(";");
                let deals: Vec<_> = (sheet.deals.iter())
                    .map(|d| format!("{}>{}>{}", d.table, all(&d.gave), all(&d.got)))
                    .collect();
                let piles: Vec<_> = (sheet.piles.iter())
                    .map(|p| format!("{}.{}>{}", p.page, p.number, all(&p.items)))
                    .collect();
                format!(
                    "{head}\t{have}\t{skills}\t{vitals}\t{}\t{taken}\t{}\t{}",
                    bags.join(";"),
                    deals.join("|"),
                    piles.join("|")
                )
            })
            .collect()
    }

    /// `anew`, or `id, by, page, seq, below, x, y, z, number:loose;...` by tabs, with nothing last once the heap is gone.
    pub fn lies(&mut self) -> Vec<String> {
        let (anew, all) = std::mem::take(&mut self.inner.lies);
        let heaps = all.into_iter().map(|l| {
            let heap = l.heap.unwrap_or_default();
            let at = heap.at.unwrap_or_default();
            let items: Vec<_> = (heap.items.iter())
                .map(|i| format!("{}:{}", i.number, loose(i)))
                .collect();
            let (id, by, page, seq) = (l.id, l.player_id, l.page, l.seq);
            let (below, items) = (u8::from(heap.below), items.join(";"));
            format!(
                "{id}\t{by}\t{page}\t{seq}\t{below}\t{}\t{}\t{}\t{items}",
                at.x, at.y, at.z
            )
        });
        (anew.then(|| "anew".into()).into_iter().chain(heaps)).collect()
    }

    /// `does` is a `ZoneTradeDoes`; `player` is for asking and accepting, `items` all that is offered, as in
    /// `heap`, and `table` the one agreed to. An offer that cannot be read is one the zone refuses.
    pub fn trade(&self, does: i32, player: u32, items: &str, table: u32) -> Vec<u8> {
        let all = items.split(';').filter(|_| !items.is_empty());
        let read: Option<Vec<_>> = all.enumerate().map(one).collect();
        Predictor::trade(ZoneTrade {
            does,
            player,
            items: read.unwrap_or_else(|| vec![ZoneLoose::default()]),
            table,
        })
    }

    /// The last it was told of a trade, empty for none since it joined: `stands, player, table, agreed, they agreed,
    /// mine, theirs` by tabs, `stands` as in `ZoneTableStands`, and `loose;...` for each of the last two.
    pub fn table(&self) -> String {
        let Some(t) = &self.inner.table else {
            return String::new();
        };
        let list = |all: &[ZoneLoose]| all.iter().map(loose).collect::<Vec<_>>().join(";");
        let agreed = [t.agreed, t.they_agreed].map(u8::from);
        format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}",
            t.stands,
            t.player,
            t.table,
            agreed[0],
            agreed[1],
            list(&t.mine),
            list(&t.theirs)
        )
    }

    pub fn part(&mut self) {
        self.inner.part();
    }

    pub fn look(&self, worn: Vec<String>, held: String, allies: Vec<String>) -> Vec<u8> {
        Predictor::look(look(worn, held, allies))
    }

    /// Those who go with the player as the next input is to have them:
    /// `[number, x, y, z, yaw, riding, blows, step, guarding, sheathed]` each.
    pub fn band(&mut self, allies: &[f64]) {
        let (all, _) = allies.as_chunks::<ALLY>();
        self.inner.band(
            all.iter()
                .map(
                    |&[
                        number,
                        x,
                        y,
                        z,
                        yaw,
                        riding,
                        blows,
                        step,
                        guarding,
                        sheathed,
                    ]| ZoneAlly {
                        number: number as u32,
                        foot: Some(Vec3F {
                            x: x as f32,
                            y: y as f32,
                            z: z as f32,
                        }),
                        yaw: yaw as f32,
                        riding: riding != 0.0,
                        pose: Some(ZonePose {
                            blows: blows as u32,
                            step: step as u32,
                            guarding: guarding != 0.0,
                            sheathed: sheathed != 0.0,
                            ..Default::default()
                        }),
                    },
                )
                .collect(),
        );
    }

    /// Steps the local player a tick on foot and returns the frame to send,
    /// empty before the zone has placed it. `does` is as `hands` reads it.
    pub fn walk(
        &mut self,
        x: f32,
        z: f32,
        yaw: f32,
        pitch: f32,
        jump: bool,
        does: &[f64],
    ) -> Vec<u8> {
        let input = Input {
            x,
            z,
            yaw,
            pitch,
            jump,
            ..Input::default()
        };
        self.inner.input(input, hands(does)).unwrap_or_default()
    }

    /// The same for one whose horse has them at a place, who was put there, or
    /// who is in the dungeon.
    pub fn ride(&mut self, x: f32, y: f32, z: f32, yaw: f32, pitch: f32, does: &[f64]) -> Vec<u8> {
        let input = Input {
            yaw,
            pitch,
            ride: ride([x, y, z]),
            ..Input::default()
        };
        self.inner.input(input, hands(does)).unwrap_or_default()
    }

    /// Tells of a thing in the dungeon: its id, which of `ZoneMarkKind`, how it
    /// is, and where, for one that was put there.
    pub fn mark(&self, id: String, kind: i32, value: i32, at: &[f32]) -> Vec<u8> {
        Predictor::mark(ZoneMark {
            id,
            kind,
            value,
            at: <[f32; 3]>::try_from(at)
                .ok()
                .map(|[x, y, z]| Vec3F { x, y, z }),
        })
    }

    /// What was told of the dungeon since last asked: a kind, a value, an id
    /// and where it is, if it was put there, tab between the parts; after
    /// `anew`, all there is.
    pub fn marks(&mut self) -> Vec<String> {
        let (anew, marks) = self.inner.marks();
        let known = marks
            .into_iter()
            .filter(|m| m.kind() != ZoneMarkKind::Unspecified)
            .map(|m| {
                let at =
                    m.at.map(|f| format!("\t{}\t{}\t{}", f.x, f.y, f.z))
                        .unwrap_or_default();
                format!("{}\t{}\t{}{at}", m.kind, m.value, m.id)
            });
        anew.then(|| "anew".into())
            .into_iter()
            .chain(known)
            .collect()
    }

    /// `[what, a number]`: 1 and the player's id for a welcome, 2 and how far
    /// the prediction was off for a snapshot, 3 and why for a refusal,
    /// 4 when there is something in `things`, `lies` or `marks` or a door has moved,
    /// 5 when there is something in `owns`, 6 when `table` is another, or 0.
    pub fn hear(&mut self, frame: &[u8]) -> Vec<f64> {
        match self.inner.hear(frame) {
            Heard::Welcome(id) => vec![1.0, f64::from(id)],
            Heard::Snapshot { tick, correction } => {
                vec![2.0, f64::from(correction), tick as f64]
            }
            Heard::Refused(kind) => vec![3.0, f64::from(kind)],
            Heard::Things => vec![4.0, 0.0],
            Heard::Own => vec![5.0, 0.0],
            Heard::Table => vec![6.0, 0.0],
            Heard::Nothing => vec![0.0, 0.0],
        }
    }

    pub fn take(&self, number: u32, house: String, id: u32) -> Vec<u8> {
        Predictor::ask(ZoneAsk {
            number,
            house,
            ask: Some(zone_ask::Ask::Take(id)),
        })
    }

    pub fn put(&self, number: u32, house: String, into: u32, slot: u32, r#ref: String) -> Vec<u8> {
        Predictor::ask(ZoneAsk {
            number,
            house,
            ask: Some(zone_ask::Ask::Put(ZonePut { into, slot, r#ref })),
        })
    }

    pub fn gate(&mut self, gate: u32, swung: i32) -> Vec<u8> {
        self.inner.gate(gate, swung)
    }

    /// 0 for a shut door, or which way it was pushed.
    pub fn swung(&self, gate: u32) -> i32 {
        self.inner.swung(gate)
    }

    /// What was told of the houses since last asked, tab between the parts:
    /// `anew`, `yes` or `no` and a number, or `take`, `back` or `put` and the
    /// house and what.
    pub fn things(&mut self) -> Vec<String> {
        self.inner
            .things()
            .into_iter()
            .filter_map(|t| {
                let t = match t {
                    Thing::Anew => return Some("anew".into()),
                    Thing::Answered(n, true) => return Some(format!("yes\t{n}")),
                    Thing::Answered(n, false) => return Some(format!("no\t{n}")),
                    Thing::Changed(t) => t,
                };
                let house = t.house;
                Some(match t.change? {
                    zone_thing::Change::Taken(id) => format!("take\t{house}\t{id}"),
                    zone_thing::Change::Back(id) => format!("back\t{house}\t{id}"),
                    zone_thing::Change::Put(p) => {
                        format!("put\t{house}\t{}\t{}\t{}", p.into, p.slot, p.r#ref)
                    }
                })
            })
            .collect()
    }

    /// `[x, y, z, rise, in the air]` of the local player, empty before the zone
    /// has placed it.
    pub fn me(&self) -> Vec<f32> {
        self.inner.me().map_or_else(Vec::new, |s| {
            let [x, y, z] = s.foot;
            vec![
                x,
                y,
                z,
                s.rise.unwrap_or(0.0),
                f32::from(u8::from(s.rise.is_some())),
            ]
        })
    }

    /// `[id, 0, x, y, z, yaw, pitch, in the air, riding, blows, step, guarding,
    /// sheathed, shots, drawn, act, acts, hurts, dead, below, string, tugs, spell, minion, whole]` of each other player as the last
    /// snapshot had them, each followed by those who go with them, who have the number they
    /// go by and one more in the second place.
    pub fn others(&self) -> Vec<f64> {
        self.inner
            .others()
            .iter()
            .flat_map(|p| {
                let (id, does) = (p.player_id, [p.rise.is_some(), p.riding, p.below]);
                let own = seen(id, 0, p.foot, [p.yaw, p.pitch], does, p.pose);
                let allies = p.allies.iter().map(move |a| {
                    let n = a.number.saturating_add(1);
                    seen(
                        id,
                        n,
                        a.foot,
                        [a.yaw, 0.0],
                        [false, a.riding, p.below],
                        Some(a.pose.unwrap_or_default()),
                    )
                });
                std::iter::once(own).chain(allies).flatten()
            })
            .collect()
    }

    /// Tells where the foes are that this page moves: an id and a kind, tab
    /// between them, and `[x, y, z, yaw, pitch, blows, step, guarding, shots,
    /// drawn, torch, below]` of each.
    pub fn lead(&self, names: Vec<String>, all: &[f64]) -> Vec<u8> {
        let (at, _) = all.as_chunks::<FOE>();
        let foes = names.iter().zip(at).filter_map(|(name, a)| {
            let (id, kind) = name.split_once('\t')?;
            Some(ZoneFoe {
                id: id.into(),
                kind: kind.into(),
                led_by: 0,
                foot: Some(Vec3F {
                    x: a[0] as f32,
                    y: a[1] as f32,
                    z: a[2] as f32,
                }),
                yaw: a[3] as f32,
                pitch: a[4] as f32,
                pose: Some(ZonePose {
                    blows: a[5] as u32,
                    step: a[6] as u32,
                    guarding: a[7] != 0.0,
                    shots: a[8] as u32,
                    drawn: a[9] as f32,
                    ..Default::default()
                }),
                torch: a[10] != 0.0,
                below: a[11] != 0.0,
            })
        });
        Predictor::lead(foes.collect())
    }

    /// `id, kind, who moves it` of each foe anyone is near, tab between them.
    pub fn foe_names(&self) -> Vec<String> {
        let all = self.inner.foes().iter();
        all.map(|f| format!("{}\t{}\t{}", f.id, f.kind, f.led_by))
            .collect()
    }

    /// The same as `lead` has of each, in the order of `foe_names`.
    pub fn foes(&self) -> Vec<f64> {
        self.inner
            .foes()
            .iter()
            .flat_map(|f| -> [f64; FOE] {
                let (foot, pose) = (f.foot.unwrap_or_default(), f.pose.unwrap_or_default());
                [
                    foot.x.into(),
                    foot.y.into(),
                    foot.z.into(),
                    f.yaw.into(),
                    f.pitch.into(),
                    pose.blows.into(),
                    pose.step.into(),
                    u8::from(pose.guarding).into(),
                    pose.shots.into(),
                    pose.drawn.into(),
                    u8::from(f.torch).into(),
                    u8::from(f.below).into(),
                ]
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn blow(
        &self,
        foe: String,
        limb: u32,
        harm: f32,
        gone: u32,
        x: f32,
        z: f32,
        dazes: f32,
    ) -> Vec<u8> {
        Predictor::blow(ZoneBlow {
            foe,
            limb,
            harm,
            gone,
            way: Some(Vec2F { x, y: z }),
            dazes,
            player_id: 0,
        })
    }

    pub fn search(&self, foe: String, r#ref: String, count: u32, had: u32) -> Vec<u8> {
        Predictor::search(ZoneSearch {
            foe,
            takes: Some(ZoneTaken { r#ref, count }),
            had,
        })
    }

    /// What was told of foes since last asked, tab between the parts: `anew`;
    /// `blow`, the foe, who struck, x and z of the way, and for how long it is
    /// put off; `fate`, the foe, whether it is dead, what it has lost, what its
    /// limbs have left with commas, and what was taken as `ref:count` with
    /// commas; `forgotten` and the foe; or `late`, the foe, what and how many.
    pub fn fights(&mut self) -> Vec<String> {
        let told = self.inner.fights();
        let blows = told.blows.iter().map(|b| {
            let way = b.way.unwrap_or_default();
            let (foe, by) = (&b.foe, b.player_id);
            format!("blow\t{foe}\t{by}\t{}\t{}\t{}", way.x, way.y, b.dazes)
        });
        let fates = told.fates.iter().map(|f| {
            if f.forgotten {
                return format!("forgotten\t{}", f.foe);
            }
            let health: Vec<_> = f.health.iter().map(f32::to_string).collect();
            let taken: Vec<_> = f
                .taken
                .iter()
                .map(|t| format!("{}:{}", t.r#ref, t.count))
                .collect();
            let (health, taken) = (health.join(","), taken.join(","));
            let dead = u8::from(f.dead);
            format!("fate\t{}\t{dead}\t{}\t{health}\t{taken}", f.foe, f.gone)
        });
        let late = told.late.iter().map(|l| {
            let t = l.takes.clone().unwrap_or_default();
            format!("late\t{}\t{}\t{}", l.foe, t.r#ref, t.count)
        });
        let anew = told.anew.then(|| "anew".to_string());
        anew.into_iter()
            .chain(blows)
            .chain(fates)
            .chain(late)
            .collect()
    }

    /// `[id, kind, x, y, z, yaw, left, does, begun]` of each creature anyone is
    /// near, as the last snapshot had them.
    pub fn creatures(&self) -> Vec<f64> {
        self.inner
            .creatures()
            .iter()
            .flat_map(|c| {
                let foot = c.foot.unwrap_or_default();
                [
                    c.creature_id.into(),
                    c.kind.into(),
                    foot.x.into(),
                    foot.y.into(),
                    foot.z.into(),
                    c.yaw.into(),
                    c.left.into(),
                    c.does.into(),
                    c.begun.into(),
                ]
            })
            .collect()
    }

    /// `[creature, ally, harm, x, z]` of each bite on the player and those who
    /// go with them since last asked; the ally is -1 for the player, and x and
    /// z the way it went.
    pub fn bites(&mut self) -> Vec<f64> {
        let bites = self.inner.bites();
        bites
            .iter()
            .flat_map(|b| {
                let way = b.way.unwrap_or_default();
                [
                    b.creature_id.into(),
                    b.ally.map_or(-1.0, f64::from),
                    b.harm.into(),
                    way.x.into(),
                    way.y.into(),
                ]
            })
            .collect()
    }

    pub fn strike(&self, creature_id: u32, harm: f32, shakes: bool) -> Vec<u8> {
        Predictor::strike(ZoneStrike {
            creature_id,
            harm,
            shakes,
        })
    }

    /// Rises whenever `members` would answer otherwise.
    pub fn changes(&self) -> u32 {
        self.inner.changes()
    }

    /// `id, 0, name, the player's body, 0, held, worn` of everyone the zone has
    /// told of, and `id, number + 1, nothing, body, lost, held, worn` of those
    /// who go with them, tab between them and commas in the last.
    pub fn members(&self) -> Vec<String> {
        self.inner
            .members()
            .flat_map(|m| {
                let look = m.look.clone().unwrap_or_default();
                let id = m.player_id;
                let own = format!(
                    "{id}\t0\t{}\tbandit\t0\t{}\t{}",
                    m.name,
                    look.held,
                    look.worn.join(",")
                );
                let allies = look.allies.into_iter().map(move |a| {
                    let n = a.number.saturating_add(1);
                    let worn = a.worn.join(",");
                    format!("{id}\t{n}\t\t{}\t{}\t{}\t{worn}", a.kind, a.gone, a.held)
                });
                std::iter::once(own).chain(allies)
            })
            .collect()
    }

    pub fn corrections(&self) -> u32 {
        self.inner.corrections()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kbve_proto::kbve::chuckrpg::v1::{
        ZoneBag, ZoneClientMessage, ZoneDeal, ZoneLies, ZoneOwn, ZonePlayer, ZoneServerMessage,
        ZoneSheet, ZoneSnapshot, ZoneTable, zone_server_message,
    };
    use prost::Message;

    #[test]
    fn whoever_has_a_pose_is_whole_if_it_is_a_plain_one_and_whoever_has_none_is_a_dot() {
        let player = |player_id, pose| ZonePlayer {
            player_id,
            foot: Some(Vec3F::default()),
            pose,
            ..Default::default()
        };
        let snapshot = ZoneSnapshot {
            players: vec![player(2, Some(ZonePose::default())), player(3, None)],
            ..Default::default()
        };
        let message = Some(zone_server_message::Message::Snapshot(snapshot));
        let mut page = ZoneClient::default();
        page.hear(&ZoneServerMessage { message }.encode_to_vec());
        let others = page.others();
        let whole: Vec<_> = others.chunks(25).map(|p| (p[0], p[24])).collect();
        assert_eq!(whole, [(2.0, 1.0), (3.0, 0.0)]);
    }

    fn sent(from: &str, to: &str) -> ZoneDeed {
        lays(from, to, "")
    }

    fn lays(from: &str, to: &str, laid: &str) -> ZoneDeed {
        let sent = ZoneClient::default().deed(
            0,
            1,
            7,
            String::new(),
            vec!["coin".into()],
            &[2],
            vec![],
            &[],
            from,
            to,
            laid,
            "7.2>coin:2:0::;iron-sword:1:4:2:sigil-of-the-edge|7.3>",
        );
        match ZoneClientMessage::decode(&sent[..]).unwrap().message {
            Some(zone_client_message::Message::Deed(deed)) => deed,
            _ => panic!("that is no deed"),
        }
    }

    #[test]
    fn a_deed_names_its_piles_and_one_that_cannot_be_read_is_of_nothing() {
        let sword = held(2, "iron-sword", 4, Some(2), "sigil-of-the-edge");
        let coins = held(1, "coin", 0, None, "");
        let two = |mut l: ZoneLoose| {
            l.item.as_mut().unwrap().count = 2;
            l
        };
        let is = ZonePile {
            page: 7,
            number: 2,
            items: vec![two(coins), sword],
        };
        assert_eq!(sent("", "").piles, [is, ZonePile::default()]);
        assert_eq!(piles(""), []);
    }

    #[test]
    fn a_deed_says_where_it_took_from_and_put_only_if_it_did() {
        let of = |from, to| {
            let deed = sent(from, to);
            [deed.from, deed.to].map(|p| p.map(|p| p.place))
        };
        let bag = |name: &str| Some(Some(zone_place::Place::Bag(name.into())));
        let shelf = |at| {
            let house = "inn@98".into();
            Some(Some(zone_place::Place::Shelf(ZoneShelf {
                house,
                at: Some(at),
            })))
        };
        assert_eq!(of("", ""), [None, None]);
        assert_eq!(
            of("source\t1\t0,0,3", "bag\tally 0"),
            [
                Some(Some(zone_place::Place::Source(ZoneSource {
                    kind: 1,
                    id: "0,0,3".into(),
                }))),
                bag("ally 0"),
            ]
        );
        assert_eq!(of("bag\tsaddle:0", ""), [bag("saddle:0"), None]);
        let put = ZonePut {
            into: 3_905_753_574,
            slot: 1,
            r#ref: "apple".into(),
        };
        assert_eq!(
            of(
                "take\tinn@98\t4294562518",
                "put\tinn@98\t3905753574\t1\tapple"
            ),
            [
                shelf(zone_shelf::At::Take(4_294_562_518)),
                shelf(zone_shelf::At::Put(put)),
            ]
        );
    }

    fn held(number: u32, r#ref: &str, wear: u32, print: Option<u32>, sigil: &str) -> ZoneLoose {
        ZoneLoose {
            number,
            item: Some(HeldItem {
                item_ref: r#ref.into(),
                count: 1,
                wear,
                ..Default::default()
            }),
            print,
            sigil: sigil.into(),
        }
    }

    #[test]
    fn a_heap_is_laid_and_told_of_with_all_that_is_in_it() {
        let deed = lays(
            "",
            "lying\t0\t0\t0\t0",
            "1\t2.5\t0\t-3\tiron-sword:1:4:2:sigil-of-the-edge;arrow:1:0::",
        );
        let nowhere = Some(zone_place::Place::Lying(ZoneLying::default()));
        assert_eq!(deed.to, Some(ZonePlace { place: nowhere }));
        let heap = ZoneHeap {
            at: Some(Vec3F {
                x: 2.5,
                y: 0.0,
                z: -3.0,
            }),
            below: true,
            items: vec![
                held(1, "iron-sword", 4, Some(2), "sigil-of-the-edge"),
                held(2, "arrow", 0, None, ""),
            ],
        };
        assert_eq!(deed.heap, Some(heap.clone()));
        assert_eq!(sent("", "").heap, None);
        for wrong in ["1\t2\t3", "1\t2\t3\t4\tarrow:x:0::", "1\t2\t3\t4\t"] {
            assert_eq!(lays("", "", wrong).heap, Some(ZoneHeap::default()));
        }
        let mut client = ZoneClient::default();
        let gone = ZoneLies {
            page: 9,
            seq: 4,
            ..Default::default()
        };
        let lies = ZoneLies {
            id: 1 << 52,
            heap: Some(heap),
            player_id: 3,
            ..Default::default()
        };
        client.inner.lies = (true, vec![lies, gone]);
        let told = [
            "anew",
            "4503599627370496\t3\t0\t0\t1\t2.5\t0\t-3\t1:iron-sword:1:4:2:sigil-of-the-edge;2:arrow:1:0::",
            "0\t0\t9\t4\t0\t0\t0\t0\t",
        ];
        assert_eq!(client.lies(), told);
        assert!(client.lies().is_empty());
    }

    #[test]
    fn a_trade_is_said_and_told_as_a_heap_is() {
        let mut client = ZoneClient::default();
        let said = |items| {
            let sent = client.trade(3, 9, items, 4);
            match ZoneClientMessage::decode(&sent[..]).unwrap().message {
                Some(zone_client_message::Message::Trade(trade)) => trade,
                _ => panic!("that is no trade"),
            }
        };
        let offer = "iron-sword:1:4:2:sigil-of-the-edge;arrow:1:0::";
        let items = vec![
            held(1, "iron-sword", 4, Some(2), "sigil-of-the-edge"),
            held(2, "arrow", 0, None, ""),
        ];
        let trade = ZoneTrade {
            does: 3,
            player: 9,
            items: items.clone(),
            table: 4,
        };
        assert_eq!(said(offer), trade);
        assert!(said("").items.is_empty());
        for wrong in ["arrow:x:0::", "arrow", ";"] {
            assert_eq!(said(wrong).items, [ZoneLoose::default()]);
        }
        assert_eq!(client.table(), "");
        client.inner.table = Some(ZoneTable {
            stands: 2,
            player: 7,
            table: 5,
            mine: items,
            theirs: vec![],
            agreed: false,
            they_agreed: true,
        });
        assert_eq!(client.table(), format!("2\t7\t5\t0\t1\t{offer}\t"));
    }

    #[test]
    fn a_taking_names_one_entry_of_a_heap() {
        let lying = ZoneLying {
            heap: 0,
            page: 4_000_000_000,
            seq: 7,
            number: 2,
        };
        let place = Some(zone_place::Place::Lying(lying));
        let deed = sent("lying\t0\t4000000000\t7\t2", "bag\tally 0");
        assert_eq!(deed.from, Some(ZonePlace { place }));
    }

    #[test]
    fn a_place_that_makes_no_sense_is_none_the_zone_knows() {
        for wrong in [
            "heap\t1",
            "lying\t1\t0\t0",
            "lying\t-1\t0\t0\t1",
            "take\tinn@98\tx",
            "bag",
        ] {
            assert_eq!(sent(wrong, "").from, Some(ZonePlace { place: None }));
        }
    }

    #[test]
    fn a_sheet_is_told_with_its_bags_and_the_empty_ones() {
        let mut client = ZoneClient::default();
        let have = |r#ref: &str, count| ZoneHave {
            r#ref: r#ref.into(),
            count,
        };
        let bag = |name: &str, have| ZoneBag {
            name: name.into(),
            have,
        };
        client.inner.owns.push(ZoneOwn {
            page: 5,
            ack: 9,
            sheet: Some(ZoneSheet {
                have: vec![have("coin", 3)],
                bags: vec![
                    bag("ally 0", vec![have("potion", 2), have("arrow", 7)]),
                    bag("saddle:0", vec![]),
                ],
                taken: vec![
                    held(0, "iron-sword", 4, Some(2), "sigil-of-the-edge"),
                    held(0, "photograph", 0, Some(7), ""),
                ],
                deals: vec![
                    ZoneDeal {
                        table: 12,
                        gave: vec![held(1, "coin", 0, None, ""), held(2, "arrow", 0, None, "")],
                        got: vec![held(1, "iron-sword", 4, None, "sigil-of-the-edge")],
                    },
                    ZoneDeal {
                        table: 15,
                        gave: vec![held(1, "coin", 0, None, "")],
                        got: vec![],
                    },
                ],
                piles: vec![ZonePile {
                    page: 7,
                    number: 2,
                    items: vec![held(0, "coin", 0, None, ""), held(0, "arrow", 0, None, "")],
                }],
                ..Default::default()
            }),
            ..Default::default()
        });
        client.inner.owns.push(ZoneOwn {
            sheet: Some(ZoneSheet::default()),
            ..Default::default()
        });
        assert_eq!(
            client.owns(),
            [
                "5\t9\t\t0\t0\tcoin:3\t\t\tally 0=potion:2,arrow:7;saddle:0=\tiron-sword:1:4:2:sigil-of-the-edge,photograph:1:0:7:\t12>coin:1:0::;arrow:1:0::>iron-sword:1:4::sigil-of-the-edge|15>coin:1:0::>\t7.2>coin:1:0::;arrow:1:0::",
                "0\t0\t\t0\t0\t\t\t\t\t\t\t"
            ]
        );
    }
}
