use std::collections::HashMap;

use godot::classes::web_socket_peer::State;
use godot::classes::{INode, Node, WebSocketPeer};
use godot::global::Error;
use godot::prelude::*;
use opsz_server::solo::Solo;
use serde::{Deserialize, Serialize};
use simgrid::SavedPlayer;
use simgrid::float_move::FloatBody;
use simgrid::proto::{
    self, ClientFrame, ClientMessage, EntityDelta, EntityId, Facing, Input, JoinMatch, PlayerSlot,
    ServerEvent, Snapshot,
};

use crate::predict::{Predictor, Wish};

const ROOM: i32 = 1 << 20;
/// Seconds without a snapshot, which come ten times a second, before the line counts as dead.
const SILENCE: f64 = 8.0;

#[derive(Serialize, Deserialize)]
struct SoloSave {
    version: u32,
    name: String,
    seed: u64,
    player: SavedPlayer,
}

/// A player's place in the town.
#[derive(GodotClass)]
#[class(init, base=Node)]
pub struct TownLink {
    base: Base<Node>,
    socket: Option<Gd<WebSocketPeer>>,
    solo: Option<Solo>,
    asked: bool,
    name: String,
    slot: Option<PlayerSlot>,
    kinds: HashMap<u16, String>,
    mind: Predictor,
    wish: Wish,
    todo: Vec<Input>,
    last: Option<Snapshot>,
    quiet: f64,
    solo_seed: u64,
}

#[godot_api]
impl TownLink {
    #[signal]
    fn joined(slot: i64);

    /// The town was left, or never reached; `why` is for the player to read,
    /// and `again` is whether another try may go better.
    #[signal]
    fn parted(why: GString, again: bool);

    /// Something was struck: `attacker`, `target`, `dmg`, `died`, whether it is
    /// `me`, and whether the blow is `mine`.
    #[signal]
    fn struck(blow: VarDictionary);

    /// The duel as it stands. `outcome` is Ongoing until its last one.
    #[signal]
    fn duelled(duel: VarDictionary);

    /// The player's bots: `name`, `level`, `hp`, `max_hp` and whether it is the `active` one.
    #[signal]
    fn mustered(bots: Array<VarDictionary>);

    #[signal]
    fn noted(ok: bool, text: GString);

    #[signal]
    fn saved(json: GString);

    /// Whether the address could be dialled.
    #[func]
    fn join(&mut self, url: String, name: String) -> bool {
        self.leave();
        let mut socket = WebSocketPeer::new_gd();
        socket.set_inbound_buffer_size(ROOM);
        if socket.connect_to_url(&url) != Error::OK {
            return false;
        }
        self.name = name;
        self.socket = Some(socket);
        true
    }

    #[func]
    fn play_alone(&mut self, name: String, seed: i64, json: String) {
        self.leave();
        let old = serde_json::from_str::<SoloSave>(&json)
            .ok()
            .filter(|save| save.version == 1 && save.name == name);
        let seed = old.as_ref().map_or(seed as u64, |save| save.seed);
        let town = Solo::open_saved(
            &name,
            seed,
            opsz_server::horde::ZOMBIES,
            old.map(|save| save.player),
        );
        self.name = name;
        self.solo_seed = seed;
        self.enter(town.slot(), town.registry().to_vec());
        self.solo = Some(town);
    }

    #[func]
    fn leave(&mut self) {
        if let Some(town) = self.solo.take()
            && let Some(saved) = town.finish()
        {
            self.emit_save(saved);
        }
        if let Some(mut socket) = self.socket.take() {
            socket.close();
        }
        self.asked = false;
        self.slot = None;
        self.kinds.clear();
        self.mind = Predictor::default();
        self.wish = Wish::default();
        self.todo.clear();
        self.last = None;
        self.quiet = 0.0;
    }

    fn emit_save(&mut self, player: SavedPlayer) {
        let save = SoloSave {
            version: 1,
            name: self.name.clone(),
            seed: self.solo_seed,
            player,
        };
        if let Ok(json) = serde_json::to_string(&save) {
            self.signals().saved().emit(&json);
        }
    }

    /// The way to go from now on, along x and z and at most 1 long.
    #[func]
    fn steer(&mut self, way: Vector2, run: bool) {
        let way = way.limit_length(Some(1.0)) * 127.0;
        self.wish = Wish {
            x: way.x.round() as i8,
            y: way.y.round() as i8,
            run,
        };
    }

    #[func]
    fn strike(&mut self, id: i64) {
        self.todo.push(Input::Action {
            id: proto::ACTION_ATTACK,
            target: Some(EntityId(id as u32)),
        });
    }

    #[func]
    fn challenge(&mut self, id: i64) {
        self.todo.push(Input::ChallengeNpc {
            npc: EntityId(id as u32),
        });
    }

    #[func]
    fn use_move(&mut self, slot: i64) {
        self.turn(proto::PET_ACT_MOVE, slot);
    }

    #[func]
    fn override_bot(&mut self) {
        self.turn(proto::PET_ACT_CATCH, 0);
    }

    #[func]
    fn run_off(&mut self) {
        self.turn(proto::PET_ACT_RUN, 0);
    }

    #[func]
    fn placed(&self) -> bool {
        self.mind.place().is_some()
    }

    #[func]
    fn foot(&self) -> Vector3 {
        self.mind.place().map_or(Vector3::ZERO, |(x, y)| {
            Vector3::new(x, self.mind.floor() as f32 * opsz_town::STOREY_HEIGHT, y)
        })
    }

    #[func]
    fn floor(&self) -> i32 {
        self.mind.floor()
    }

    /// The player's health and the most it can be.
    #[func]
    fn health(&self) -> Vector2i {
        self.me()
            .map_or(Vector2i::ZERO, |m| Vector2i::new(m.hp, m.max_hp))
    }

    /// How often the server has set the player right.
    #[func]
    fn corrections(&self) -> i64 {
        self.mind.corrections().into()
    }

    /// Everyone and everything else about, by its `id`: `kind`, `name`, `foot`,
    /// `yaw`, `hp` and `max_hp`.
    #[func]
    fn others(&self) -> Array<VarDictionary> {
        let Some(snap) = &self.last else {
            return Array::new();
        };
        let me = self.me().map(|m| m.eid);
        snap.entities
            .iter()
            .filter(|e| Some(e.eid) != me)
            .map(|e| {
                let name = snap
                    .players
                    .iter()
                    .find(|p| p.slot == e.owner)
                    .map_or("", |p| p.kbve_username.as_str());
                // Who steps from tile to tile is told of by the one they leave, and how far along.
                let on = f32::from(e.sub) / 255.0;
                let way = yaw(e.facing);
                vdict! {
                    "id" => i64::from(e.eid.0),
                    "kind" => self.kinds.get(&e.kind).map_or("", String::as_str),
                    "name" => name,
                    "foot" => Vector3::new(
                        proto::dequantize_pos(e.qx) + way.sin() * on,
                        e.z as f32 * opsz_town::STOREY_HEIGHT,
                        proto::dequantize_pos(e.qy) + way.cos() * on,
                    ),
                    "yaw" => way,
                    "hp" => e.hp,
                    "max_hp" => e.max_hp,
                }
            })
            .collect()
    }

    fn turn(&mut self, action: u8, arg: i64) {
        let arg = arg.clamp(0, 255) as u8;
        self.todo.push(Input::PetTurn { action, arg });
    }

    fn me(&self) -> Option<&EntityDelta> {
        let slot = self.slot?;
        let snap = self.last.as_ref()?;
        snap.entities
            .iter()
            .find(|e| e.owner == slot && e.max_hp > 0)
    }

    fn part(&mut self, why: &str, again: bool) {
        self.leave();
        self.signals().parted().emit(why, again);
    }

    fn enter(&mut self, slot: PlayerSlot, registry: Vec<proto::KindEntry>) {
        self.slot = Some(slot);
        self.kinds = registry.into_iter().map(|k| (k.kind, k.ref_id)).collect();
        self.signals().joined().emit(i64::from(slot.0));
    }

    fn live_alone(&mut self, mut town: Solo, dt: f64) {
        for event in town.step(dt) {
            self.hear(event);
        }
        if let Some(saved) = town.take_saved() {
            self.emit_save(saved);
        }
        for input in self
            .mind
            .go(dt, self.wish)
            .into_iter()
            .chain(self.todo.drain(..))
        {
            town.send(input);
        }
        self.solo = Some(town);
    }

    /// False once the line is done with.
    fn hear(&mut self, event: ServerEvent) -> bool {
        match event {
            ServerEvent::Welcome {
                your_slot,
                registry,
                ..
            } => {
                self.enter(your_slot, registry);
            }
            ServerEvent::Snapshot(snap) => {
                self.quiet = 0.0;
                self.last = Some(snap);
                if let Some(me) = self.me() {
                    let truth = FloatBody {
                        x: proto::dequantize_pos(me.qx),
                        y: proto::dequantize_pos(me.qy),
                        vx: proto::dequantize_vel(me.qvx),
                        vy: proto::dequantize_vel(me.qvy),
                    };
                    let ack = me.input_ack;
                    self.mind.settle(truth, ack, me.z);
                }
            }
            ServerEvent::Ephemeral { kind, payload, .. } => self.news(kind, &payload),
            ServerEvent::Reject { reason } => {
                self.part(&reason, false);
                return false;
            }
        }
        true
    }

    fn news(&mut self, kind: u16, payload: &[u8]) {
        match kind {
            proto::EPHEMERAL_FLOOR => {
                if let Some(change) = read::<proto::FloorChangeEvent>(payload) {
                    self.mind.transition(
                        FloatBody::at(change.tile.x as f32, change.tile.y as f32),
                        change.z,
                    );
                }
            }
            proto::EPHEMERAL_COMBAT => {
                if let Some(blow) = read::<proto::CombatEvent>(payload) {
                    let my = self.me().map(|m| m.eid.0);
                    self.signals().struck().emit(&vdict! {
                        "attacker" => i64::from(blow.attacker),
                        "target" => i64::from(blow.target),
                        "dmg" => blow.dmg,
                        "died" => blow.died,
                        "me" => my == Some(blow.target),
                        "mine" => my == Some(blow.attacker),
                    });
                }
            }
            proto::EPHEMERAL_PET_BATTLE_STATE => {
                if let Some(duel) = read::<proto::PetBattleState>(payload) {
                    self.signals().duelled().emit(&shown(&duel));
                }
            }
            proto::EPHEMERAL_PET_ROSTER => {
                if let Some(roster) = read::<proto::PetRosterSync>(payload) {
                    let bots = roster
                        .pets
                        .iter()
                        .enumerate()
                        .map(|(i, p)| {
                            vdict! {
                                "name" => p.nickname.as_str(),
                                "level" => p.level,
                                "hp" => p.hp,
                                "max_hp" => p.max_hp,
                                "active" => roster.active == Some(i as u32),
                            }
                        })
                        .collect();
                    self.signals().mustered().emit(&bots);
                }
            }
            proto::EPHEMERAL_PET_NOTICE => {
                if let Some(note) = read::<proto::PetNotice>(payload) {
                    self.signals().noted().emit(note.ok, &note.text);
                }
            }
            _ => {}
        }
    }
}

#[godot_api]
impl INode for TownLink {
    fn process(&mut self, dt: f64) {
        if let Some(town) = self.solo.take() {
            return self.live_alone(town, dt);
        }
        let Some(mut socket) = self.socket.clone() else {
            return;
        };
        socket.poll();
        while socket.get_available_packet_count() > 0 {
            let mut packet = socket.get_packet().to_vec();
            match proto::decode::<ServerEvent>(&mut packet) {
                Ok(event) => {
                    if !self.hear(event) {
                        return;
                    }
                }
                Err(e) => godot_error!("opsz: a message that cannot be read: {e}"),
            }
        }
        match socket.get_ready_state() {
            State::OPEN => {}
            State::CLOSED => {
                let why = if self.asked {
                    "The connection was lost."
                } else {
                    "The town cannot be reached."
                };
                return self.part(why, true);
            }
            _ => return,
        }
        if !self.asked {
            self.asked = true;
            let hello = ClientMessage::JoinMatch(JoinMatch {
                protocol: proto::PROTOCOL_VERSION,
                jwt: String::new(),
                kbve_username: self.name.clone(),
            });
            send(&mut socket, &hello);
        }
        self.quiet += dt;
        if self.quiet > SILENCE {
            return self.part("The town went quiet.", true);
        }
        if self.slot.is_none() {
            return;
        }
        let mut inputs = self.mind.go(dt, self.wish);
        inputs.append(&mut self.todo);
        if !inputs.is_empty() {
            let frame = ClientMessage::Frame(ClientFrame {
                client_tick: 0,
                inputs,
            });
            send(&mut socket, &frame);
        }
    }

    fn exit_tree(&mut self) {
        self.leave();
    }
}

fn send(socket: &mut Gd<WebSocketPeer>, message: &ClientMessage) {
    match proto::encode(message) {
        Ok(bytes) => {
            socket.send(&PackedByteArray::from(bytes.as_slice()));
        }
        Err(e) => godot_error!("opsz: not sent: {e}"),
    }
}

fn read<T: for<'de> serde::Deserialize<'de>>(payload: &[u8]) -> Option<T> {
    proto::decode_inner(payload)
        .inspect_err(|e| godot_error!("opsz: news that cannot be read: {e}"))
        .ok()
}

/// The turn about y that has a figure, which looks along +z, face that way.
fn yaw(facing: Facing) -> f32 {
    use std::f32::consts::{FRAC_PI_2, PI};
    match facing {
        Facing::Down => 0.0,
        Facing::Up => PI,
        Facing::Left => -FRAC_PI_2,
        Facing::Right => FRAC_PI_2,
    }
}

fn shown(duel: &proto::PetBattleState) -> VarDictionary {
    let fighter = |team: &[proto::PetBattler], at: u8| {
        team.get(usize::from(at))
            .map_or_else(VarDictionary::new, |b| {
                vdict! {
                    "name" => b.nickname.as_str(),
                    "level" => b.level,
                    "hp" => b.hp,
                    "max_hp" => b.max_hp,
                }
            })
    };
    let moves: Array<VarDictionary> = duel
        .moves
        .iter()
        .map(|m| {
            vdict! {
                "slot" => i64::from(m.slot),
                "name" => m.name.replace('-', " "),
                "element" => m.element.as_str(),
                "pp" => i64::from(m.pp),
            }
        })
        .collect();
    let log: Array<GString> = duel.events.iter().map(|e| GString::from(&e.text)).collect();
    vdict! {
        "mine" => &fighter(&duel.player, duel.p_active),
        "theirs" => &fighter(&duel.enemy, duel.e_active),
        "moves" => &moves,
        "log" => &log,
        "outcome" => duel.outcome.as_str(),
        "seconds" => f64::from(duel.deadline_ms) / 1000.0,
    }
}
