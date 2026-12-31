use godot::classes::web_socket_peer::State;
use godot::classes::{INode, Node, WebSocketPeer};
use godot::global::Error;
use godot::prelude::*;
use kbve_proto::kbve::chuckrpg::v1::{ZoneCreatureKind, ZoneLook, ZoneRefusalKind};
use kbve_proto::kbve::common::v1::Vec3F;
use psx_client::{Hands, Heard, Predictor};
use psx_sim::Input;
use psx_sim::zone::DOOR;

use crate::pace::Pace;

/// The welcome tells of all that lies on the ground, which is past Godot's own 64 KiB.
const ROOM: i32 = 4 << 20;

/// A player's place in a zone.
#[derive(GodotClass)]
#[class(init, base=Node)]
pub struct ZoneLink {
    base: Base<Node>,
    mind: Predictor,
    socket: Option<Gd<WebSocketPeer>>,
    asked: bool,
    name: String,
    pace: Pace,
    wish: Input,
    /// Where the player was a tick ago.
    was: Option<Vector3>,
}

#[godot_api]
impl ZoneLink {
    #[signal]
    fn joined(player: i64);

    /// The zone was left, or never reached; `why` is for the player to read,
    /// and `again` is whether another try may go better.
    #[signal]
    fn parted(why: GString, again: bool);

    /// Whether the address could be dialled. Nobody signs in here yet, so a zone
    /// that has accounts refuses.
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
    fn leave(&mut self) {
        if let Some(mut socket) = self.socket.take() {
            socket.close();
        }
        self.mind.part();
        self.asked = false;
        self.was = None;
        self.wish = Input::default();
        self.pace = Pace::default();
    }

    /// What the player wants from now on: the way to go along x and z, at most 1
    /// long, and where they look. A jump is kept until a tick has it.
    #[func]
    fn steer(&mut self, way: Vector2, yaw: f32, pitch: f32, jump: bool) {
        let way = way.limit_length(Some(1.0));
        self.wish = Input {
            x: way.x,
            z: way.y,
            yaw,
            pitch,
            jump: jump || self.wish.jump,
            ..Input::default()
        };
    }

    #[func]
    fn placed(&self) -> bool {
        self.mind.me().is_some()
    }

    /// Where the player's feet are to be drawn, between the last two ticks.
    #[func]
    fn foot(&self) -> Vector3 {
        let Some(now) = self.stands() else {
            return Vector3::ZERO;
        };
        self.was.unwrap_or(now).lerp(now, self.pace.part())
    }

    /// How often the zone has set the player right.
    #[func]
    fn corrections(&self) -> i64 {
        self.mind.corrections().into()
    }

    /// Everyone and everything else about: `key`, `kind`, `name`, `foot`, `yaw`, `dead`.
    #[func]
    fn others(&self) -> Array<VarDictionary> {
        let below = self.mind.me().is_some_and(|m| m.below);
        let mut all = Array::new();
        for p in self.mind.others().iter().filter(|p| p.below == below) {
            let member = self.mind.members().find(|m| m.player_id == p.player_id);
            all.push(&vdict! {
                "key" => format!("player {}", p.player_id),
                "kind" => "player",
                "name" => member.map_or("", |m| &m.name),
                "foot" => at(p.foot),
                "yaw" => p.yaw,
                "dead" => p.pose.as_ref().is_some_and(|p| p.dead),
            });
        }
        for f in self.mind.foes().iter().filter(|f| f.below == below) {
            all.push(&vdict! {
                "key" => format!("foe {}", f.id),
                "kind" => f.kind.as_str(),
                "name" => "",
                "foot" => at(f.foot),
                "yaw" => f.yaw,
                "dead" => f.pose.as_ref().is_some_and(|p| p.dead),
            });
        }
        for c in self.mind.creatures().iter().filter(|_| !below) {
            let kind = match c.kind() {
                ZoneCreatureKind::Wolf => "wolf",
                ZoneCreatureKind::Villager => "villager",
                ZoneCreatureKind::Unspecified => continue,
            };
            all.push(&vdict! {
                "key" => format!("creature {}", c.creature_id),
                "kind" => kind,
                "name" => "",
                "foot" => at(c.foot),
                "yaw" => c.yaw,
                "dead" => c.left <= 0.0,
            });
        }
        all
    }

    fn stands(&self) -> Option<Vector3> {
        self.mind.me().map(|m| Vector3::from_array(m.foot))
    }

    fn lost(&mut self, why: &str, again: bool) {
        self.leave();
        self.signals().parted().emit(why, again);
    }

    fn tick(&mut self, socket: &mut Gd<WebSocketPeer>) {
        self.was = self.stands();
        if let Some(frame) = self.mind.input(self.wish, Hands::default()) {
            self.wish.jump = false;
            socket.send(&PackedByteArray::from(frame));
        }
    }
}

#[godot_api]
impl INode for ZoneLink {
    fn process(&mut self, dt: f64) {
        let Some(mut socket) = self.socket.clone() else {
            return;
        };
        socket.poll();
        let state = socket.get_ready_state();
        if state == State::CONNECTING {
            return;
        }
        if !self.asked && state == State::OPEN {
            self.asked = true;
            let look = ZoneLook::default();
            let frame = self.mind.join(&self.name, "", DOOR, false, look);
            socket.send(&PackedByteArray::from(frame));
        }
        while socket.get_available_packet_count() > 0 {
            match self.mind.hear(socket.get_packet().as_slice()) {
                Heard::Welcome(id) => self.signals().joined().emit(i64::from(id)),
                Heard::Refused(kind) => {
                    let (why, again) = refusal(kind);
                    return self.lost(why, again);
                }
                _ => {}
            }
            // One who heard of it may have left.
            if self.socket.as_ref() != Some(&socket) {
                return;
            }
        }
        if state == State::CLOSED {
            let (why, again) = closed(socket.get_close_code(), self.mind.me().is_some());
            return self.lost(why, again);
        }
        // Nothing here reads these yet, and they are kept until they are.
        self.mind.things();
        self.mind.marks();
        self.mind.fights();
        self.mind.bites();
        self.mind.owns.clear();
        self.mind.lies = Default::default();
        for _ in 0..self.pace.due(dt) {
            self.tick(&mut socket);
        }
    }

    fn exit_tree(&mut self) {
        self.leave();
    }
}

fn at(v: Option<Vec3F>) -> Vector3 {
    v.map_or(Vector3::ZERO, |v| Vector3::new(v.x, v.y, v.z))
}

/// As `refusal`, once the line is closed. Godot drops a refusal that comes with
/// the close right behind it; what is left of it is a close without a code, 0,
/// where a line that broke has -1.
fn closed(code: i32, placed: bool) -> (&'static str, bool) {
    if code == 0 && !placed {
        (
            "The valley turned you away. It is full, another version's, or for those who sign in.",
            false,
        )
    } else {
        ("The connection was lost.", true)
    }
}

/// Why, for the player to read, and whether it may go better in a while.
fn refusal(kind: i32) -> (&'static str, bool) {
    match ZoneRefusalKind::try_from(kind) {
        Ok(ZoneRefusalKind::SignIn) => (
            "Only those who sign in play here, and HD cannot do that yet.",
            false,
        ),
        Ok(ZoneRefusalKind::Full) => ("The valley is full.", true),
        Ok(ZoneRefusalKind::Ground) => (
            "This valley is another version's, or for those who sign in, which HD cannot do yet.",
            false,
        ),
        Ok(ZoneRefusalKind::Elsewhere) => ("This account has joined from somewhere else.", false),
        _ => ("The valley turned you away.", true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_full_valley_is_asked_again() {
        let again = |kind: ZoneRefusalKind| refusal(kind as i32).1;
        assert!(again(ZoneRefusalKind::Full));
        assert!(!again(ZoneRefusalKind::SignIn));
        assert!(!again(ZoneRefusalKind::Ground));
        assert!(!again(ZoneRefusalKind::Elsewhere));
    }

    #[test]
    fn a_line_that_breaks_is_taken_up_again() {
        assert!(closed(-1, false).1 && closed(-1, true).1);
        assert!(closed(1001, false).1 && closed(0, true).1);
        assert!(!closed(0, false).1);
    }
}
