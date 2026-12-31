//! Wire protocol for the KBVE mmorpgs: what a client may say, what the server
//! replicates back, and over which channel.
//!
//! What a third axis changes is in [`dim2`] and [`dim3`], behind features of
//! the same name; the rest is here. Linked by servers and wasm clients, so
//! nothing only one of them can build: no renderer, no tokio, no axum.
#![deny(missing_docs)]

use bevy::prelude::*;
use lightyear::prelude::*;
use serde::{Deserialize, Serialize};

#[cfg(feature = "2d")]
pub mod dim2;
#[cfg(feature = "3d")]
pub mod dim3;
#[cfg(feature = "2d")]
pub mod view;

/// The server's simulation rate, and the client's: lightyear interpolates the
/// remainder.
pub const TICK_HZ: u16 = 30;

/// Who a replicated entity belongs to, as the server sees it: the netcode
/// client id, a guest having no account.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct PlayerId(pub u64);

/// Display name above a character, assigned by the server: `guest-<6 chars>`
/// or a KBVE username.
#[derive(Component, Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Reflect)]
pub struct PlayerName(pub String);

/// Whether this character is a guest, so the client can badge it.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct Guest(pub bool);

/// Which outfit this character is wearing, as an index into the client's
/// wardrobe, whose lookup wraps: the server has no wardrobe, and everyone is
/// told the same number.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct Outfit(pub u8);

/// A body the server drives, rather than a player, by an id both ends can
/// name it by. What it looks like is [`Outfit`].
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct NpcId(pub u64);

/// What is left of something, and what it started with. `current` at zero
/// means dead; a marker would be a second fact able to contradict it.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct Health {
    /// Remaining health, in tenths of a point: the unit the game's pools
    /// count in, so a share of a blow has somewhere to land. Zero is dead.
    pub current: u16,
    /// What `current` is measured against, for the bar over the head.
    pub max: u16,
}

impl Health {
    /// A body at full health.
    pub fn full(max: u16) -> Self {
        Self { current: max, max }
    }

    /// Whether this body has run out.
    pub fn is_dead(&self) -> bool {
        self.current == 0
    }

    /// Puts `amount` back, stopping at the top: the one way health comes
    /// back, whatever brings it -- a spell, a drink, a hand up, a bed.
    pub fn restore(&mut self, amount: u32) {
        let amount = amount.min(u32::from(u16::MAX)) as u16;
        self.current = self.current.saturating_add(amount).min(self.max);
    }
}

/// What a body has left to spend, and what it started with. Tenths of a
/// point, handed out whole on ticks both ends agree on; see `dim2::whole_on`.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct Energy {
    /// What is left. Zero is out of breath rather than dead.
    pub current: u16,
    /// What `current` is measured against, for the bar in the corner.
    pub max: u16,
}

impl Energy {
    /// A body with its wind back.
    pub fn full(max: u16) -> Self {
        Self { current: max, max }
    }

    /// Takes `amount` off, stopping at nothing.
    pub fn spend(&mut self, amount: u16) {
        self.current = self.current.saturating_sub(amount);
    }

    /// Puts `amount` back, stopping at the top.
    pub fn restore(&mut self, amount: u16) {
        self.current = self.current.saturating_add(amount).min(self.max);
    }
}

/// What a body has worked up in a fight, in tenths of a point like every pool.
///
/// The server's to fill and to spend; a rage blow in `dim2::swing` costs it.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct Rage {
    /// What is worked up.
    pub current: u16,
    /// What `current` is measured against.
    pub max: u16,
}

impl Rage {
    /// A body that has not been in a fight.
    pub fn empty(max: u16) -> Self {
        Self { current: 0, max }
    }

    /// Takes `amount` off, stopping at nothing.
    pub fn spend(&mut self, amount: u16) {
        self.current = self.current.saturating_sub(amount);
    }

    /// Puts `amount` on, stopping at the top.
    pub fn restore(&mut self, amount: u16) {
        self.current = self.current.saturating_add(amount).min(self.max);
    }
}

/// What a body has to cast with, in tenths of a point like every pool.
///
/// The server's: `rareicon-server`'s `spells` spends it and its `vitals`
/// refills it.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct Mana {
    /// What is left.
    pub current: u16,
    /// What `current` is measured against.
    pub max: u16,
}

impl Mana {
    /// A body with its mana back.
    pub fn full(max: u16) -> Self {
        Self { current: max, max }
    }

    /// Takes `amount` off, stopping at nothing.
    pub fn spend(&mut self, amount: u16) {
        self.current = self.current.saturating_sub(amount);
    }

    /// Puts `amount` back, stopping at the top.
    pub fn restore(&mut self, amount: u16) {
        self.current = self.current.saturating_add(amount).min(self.max);
    }
}

/// A swing a client asked for, and who it was aimed at: the range, the
/// cooldown, the cost and the roll are the server's.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct Strike {
    /// Which slot on the bar, counted the way the shared table counts it.
    pub slot: u8,
    /// Who it is aimed at, or `None` for a swing at nothing.
    pub target: Option<TargetId>,
    /// Whether a weapon was drawn, which the server cannot see: what a body
    /// holds is drawn by the client's rig and never replicated.
    pub armed: bool,
    /// The way it was swung, as [`Strike::aim`] packs it: the server holds a
    /// blow to the arc it was swung in, which it cannot tell for a body
    /// standing still. Nought for a way nobody said.
    pub toward: [i8; 2],
}

impl Strike {
    /// `way` packed for the wire, a unit vector to a byte a side.
    pub fn aim(way: Vec2) -> [i8; 2] {
        let way = way.normalize_or_zero() * 127.0;
        [way.x.round() as i8, way.y.round() as i8]
    }

    /// The way it was swung, or nought where nobody said.
    pub fn way(&self) -> Vec2 {
        Vec2::new(f32::from(self.toward[0]), f32::from(self.toward[1])).normalize_or_zero()
    }
}

/// Who an ability is aimed at, by the ids both ends agree on: a client's
/// `Entity` means nothing to the server.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect)]
pub enum TargetId {
    /// One of the server's own bodies.
    Npc(u64),
    /// Another player.
    Player(u64),
    /// Somebody's companion, named the way the party names one: whose it is
    /// and which place it walks in. Not an id of its own, because a companion
    /// has none -- it is the pair that identifies it, and the pair is what
    /// both ends already agree on.
    Companion {
        /// Whose party it is in.
        owner: u64,
        /// Its place in that party. See `dim2::Companion::slot`.
        slot: u8,
    },
    /// A creature the world grew, by the tile it grew on. The same name the
    /// overlay keys a carcass by, and for the same reason: a creature walks
    /// off that tile at once, so where it stands identifies nothing.
    Beast(
        /// Its birth tile's x and y, which together name it.
        i32,
        i32,
        /// Which of the tile's slimes, once one has split: see
        /// `rareicon_world::fauna::brood_of`. Nought for anything else.
        u16,
    ),
}

/// Ordered and reliable: joins, names, chat. Everything that is a fact rather
/// than a sample.
pub struct GameChannel;

/// The client's one-shot hello, saying it is ready to be given a character.
/// No credential: the `ConnectToken` already proved who it is.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct JoinRequest;

/// The server's answer: who you are and which entity is yours.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct JoinAccepted {
    /// Server-assigned id for this session, matching the [`PlayerId`] on the
    /// replicated character.
    pub player_id: u64,
    /// Display name the server settled on, which is the one to render: a
    /// guest's is minted server-side and a signed-in player's comes from the
    /// token, so neither is the client's to choose.
    pub name: String,
    /// Whether the session is anonymous, so the client can badge it.
    pub guest: bool,
}

/// Registers everything that is the same in either dimension. Called by
/// [`dim2::ProtocolPlugin`] and [`dim3::ProtocolPlugin`], and not public, so
/// nobody registers half a protocol.
#[cfg_attr(not(any(feature = "2d", feature = "3d")), expect(dead_code))]
pub(crate) fn register_shared(app: &mut App) {
    app.add_channel::<GameChannel>(ChannelSettings {
        mode: ChannelMode::OrderedReliable(ReliableSettings::default()),
        ..default()
    })
    .add_direction(NetworkDirection::Bidirectional);

    app.register_message::<JoinRequest>()
        .add_direction(NetworkDirection::ClientToServer);
    app.register_message::<JoinAccepted>()
        .add_direction(NetworkDirection::ServerToClient);

    // Identity. Replicated but not predicted: a name does not move, and
    // predicting one only creates a rollback that can disagree with itself.
    app.component::<PlayerId>().replicate();
    app.component::<PlayerName>().replicate();
    app.component::<Guest>().replicate();
    app.component::<Outfit>().replicate();

    // The server's own bodies. Replicated but not predicted: no client sends
    // input for one, so there is nothing to predict from and nothing a
    // rollback could correct -- the client is a viewer of these, and smoothing
    // them is interpolation's job rather than prediction's.
    app.component::<NpcId>().replicate();

    // Health belongs to players too, once damage is the server's. It is
    // registered once, here, so that adding the player half later is a change
    // to who carries the component rather than to the wire.
    app.component::<Health>().replicate();

    // Predicted as well, unlike health: the owner's own keys spend it. No
    // tolerance, both ends handing out the same points on the same ticks.
    app.component::<Energy>()
        .replicate()
        .predict()
        .with_rollback_condition(|confirmed: &Energy, predicted: &Energy| {
            pool_differs(
                (confirmed.current, confirmed.max),
                (predicted.current, predicted.max),
            )
        });
    // Predicted for the reason energy is: the owner's rage key spends it, in
    // `dim2::swing`, which both ends run.
    app.component::<Rage>()
        .replicate()
        .predict()
        .with_rollback_condition(|confirmed: &Rage, predicted: &Rage| {
            pool_differs(
                (confirmed.current, confirmed.max),
                (predicted.current, predicted.max),
            )
        });
    // Replicated only: nothing this client runs spends it.
    app.component::<Mana>().replicate();
}

/// Tenths of a point a predicted pool may stand off the server's before a
/// rollback: a few ticks of what drains or comes back by itself, which the
/// server counts a tick ahead. A blow, a spend or a sip moves one by more.
const POOL_EPSILON: u16 = 25;

/// A pool's `(current, max)` confirmed against predicted.
fn pool_differs(confirmed: (u16, u16), predicted: (u16, u16)) -> bool {
    confirmed.1 != predicted.1 || confirmed.0.abs_diff(predicted.0) > POOL_EPSILON
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_body_is_at_full_health() {
        let health = Health::full(220);

        assert_eq!(health.current, health.max);
        assert!(
            !health.is_dead(),
            "a body spawned at full health read as dead"
        );
    }

    #[test]
    fn a_body_at_zero_is_dead() {
        let mut health = Health::full(220);
        health.current = 0;

        assert!(health.is_dead());
    }

    /// Death is `current == 0` and nothing else, so a body on its last point is
    /// still standing. Off-by-one here is a corpse that keeps fighting or a
    /// fighter that drops early, and neither is visible until it is.
    #[test]
    fn one_point_left_is_still_alive() {
        let mut health = Health::full(220);
        health.current = 1;

        assert!(!health.is_dead(), "a body with a point left read as dead");
    }
}
