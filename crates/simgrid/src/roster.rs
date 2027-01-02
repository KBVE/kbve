use ulid::Ulid;

use crate::proto::{self, Input};

pub type SlotInput = (proto::PlayerSlot, Input);

#[derive(Clone)]
struct RosterEntry {
    kbve_username: String,
    ulid: Ulid,
}

#[derive(Default)]
pub struct Roster {
    slots: Vec<Option<RosterEntry>>,
}

impl Roster {
    pub fn new(capacity: usize) -> Self {
        Self {
            slots: vec![None; capacity.max(1)],
        }
    }

    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    pub fn seat(&mut self, name: &str) -> Option<proto::PlayerSlot> {
        self.claim(name.to_owned(), Ulid::generate())
    }

    pub(crate) fn claim(&mut self, kbve_username: String, ulid: Ulid) -> Option<proto::PlayerSlot> {
        for (i, s) in self.slots.iter_mut().enumerate() {
            if s.is_none() {
                *s = Some(RosterEntry {
                    kbve_username,
                    ulid,
                });
                return Some(proto::PlayerSlot(i as u16));
            }
        }
        None
    }

    #[cfg(feature = "server")]
    pub(crate) fn release(&mut self, slot: proto::PlayerSlot) {
        self.unseat(slot);
    }

    /// Remove a local player's seat so the simulation harvests their save on its next tick.
    pub fn unseat(&mut self, slot: proto::PlayerSlot) {
        if let Some(s) = self.slots.get_mut(slot.0 as usize) {
            *s = None;
        }
    }

    pub fn username(&self, slot: proto::PlayerSlot) -> Option<String> {
        self.slots
            .get(slot.0 as usize)
            .and_then(|s| s.as_ref())
            .map(|e| e.kbve_username.clone())
    }

    pub fn ulid(&self, slot: proto::PlayerSlot) -> Option<Ulid> {
        self.slots
            .get(slot.0 as usize)
            .and_then(|s| s.as_ref())
            .map(|e| e.ulid)
    }

    #[cfg(feature = "server")]
    /// Slots already held by this username — used to evict prior sessions so a
    /// player can't appear as two ghosts of the same name.
    pub(crate) fn slots_for_username(&self, name: &str) -> Vec<proto::PlayerSlot> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                s.as_ref()
                    .filter(|e| e.kbve_username == name)
                    .map(|_| proto::PlayerSlot(i as u16))
            })
            .collect()
    }

    pub fn snapshot(&self) -> Vec<proto::PlayerView> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                s.as_ref().map(|e| proto::PlayerView {
                    slot: proto::PlayerSlot(i as u16),
                    kbve_username: e.kbve_username.clone(),
                    connected: true,
                })
            })
            .collect()
    }

    pub fn active_slots(&self) -> Vec<proto::PlayerSlot> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.as_ref().map(|_| proto::PlayerSlot(i as u16)))
            .collect()
    }
}
