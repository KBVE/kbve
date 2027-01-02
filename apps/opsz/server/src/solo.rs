use std::sync::{Arc, RwLock};

use bevy::app::App;
use simgrid::proto::{Input, KindEntry, PlayerSlot, ServerEvent};
use simgrid::{Roster, SIM_TICK_HZ, SlotInput};
use tokio::sync::mpsc;

use crate::world;

const TICK: f64 = 1.0 / SIM_TICK_HZ as f64;
const MOST_TICKS_AT_ONCE: u32 = 4;

pub struct Solo {
    app: App,
    inputs: mpsc::UnboundedSender<SlotInput>,
    heard: mpsc::UnboundedReceiver<ServerEvent>,
    roster: Arc<RwLock<Roster>>,
    registry: Vec<KindEntry>,
    slot: PlayerSlot,
    owed: f64,
}

impl Solo {
    pub fn open(name: &str, seed: u64, zombies: usize) -> Self {
        let (out, heard) = mpsc::unbounded_channel();
        let (inputs, rx) = mpsc::unbounded_channel();
        let mut seats = Roster::new(1);
        let slot = seats.seat(name).expect("a new roster has a free seat");
        let roster = Arc::new(RwLock::new(seats));
        let kinds = world::registry();
        let registry = kinds.entries();
        let mut app = simgrid::build_app(
            out,
            rx,
            roster.clone(),
            seed,
            world::config(),
            world::map(),
            kinds,
        );
        world::plugin(&mut app, zombies);
        Self {
            app,
            inputs,
            heard,
            roster,
            registry,
            slot,
            owed: 0.0,
        }
    }

    pub fn slot(&self) -> PlayerSlot {
        self.slot
    }

    pub fn registry(&self) -> &[KindEntry] {
        &self.registry
    }

    pub fn send(&self, input: Input) {
        let _ = self.inputs.send((self.slot, input));
    }

    pub fn step(&mut self, dt: f64) -> Vec<ServerEvent> {
        self.owed = (self.owed + dt).min(TICK * f64::from(MOST_TICKS_AT_ONCE));
        while self.owed >= TICK {
            self.owed -= TICK;
            self.app.update();
        }
        let mut events = Vec::new();
        while let Ok(mut event) = self.heard.try_recv() {
            if let ServerEvent::Snapshot(snap) = &mut event
                && let Ok(roster) = self.roster.read()
            {
                snap.players = roster.snapshot();
            }
            events.push(event);
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn last_snapshot(events: Vec<ServerEvent>) -> Option<simgrid::proto::Snapshot> {
        events.into_iter().rev().find_map(|e| match e {
            ServerEvent::Snapshot(snap) => Some(snap),
            _ => None,
        })
    }

    #[test]
    fn a_player_alone_stands_in_the_town_by_name() {
        let mut town = Solo::open("Ada", 7, 5);
        let mut seen = None;
        for _ in 0..40 {
            seen = last_snapshot(town.step(TICK)).or(seen);
        }
        let snap = seen.expect("the town tells of itself");
        assert_eq!(snap.players[0].kbve_username, "Ada");
        assert!(
            snap.entities
                .iter()
                .any(|e| e.owner == town.slot() && e.max_hp > 0)
        );
        assert!(snap.entities.len() > 5);
    }

    #[test]
    fn a_long_pause_is_not_caught_up_all_at_once() {
        let mut town = Solo::open("Ada", 7, 0);
        town.step(60.0);
        assert!(town.owed < TICK);
        assert!(town.step(0.0).is_empty());
    }
}
