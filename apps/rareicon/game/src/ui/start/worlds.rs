//! The worlds a build that keeps them offers to play alone: the last one
//! played, or a slot to start again in. See `saves`.

use std::time::{Duration, SystemTime};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use kbve_i18n::I18n;

use crate::i18n::keys::front;

/// Every slot, with when it was last played where it holds a world, and what
/// it was made on where it says. Read again whenever Solo is pressed: a world
/// may have been left since the menu rose.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Kept(pub [Option<SystemTime>; SLOTS], pub [Option<Made>; SLOTS]);

/// The land a kept world was made on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Made {
    pub seed: u32,
    /// Built by this build's world-gen, so it can be opened here.
    pub here: bool,
}

pub const SLOTS: usize = 3;

impl Kept {
    pub fn any(&self) -> bool {
        self.0.iter().any(Option::is_some)
    }

    /// The slot played last.
    pub fn last(&self) -> Option<usize> {
        (0..SLOTS)
            .filter(|at| self.0[*at].is_some())
            .max_by_key(|at| self.0[*at])
    }

    fn first_free(&self) -> usize {
        (0..SLOTS).find(|at| self.0[*at].is_none()).unwrap_or(0)
    }
}

/// The words under a world's name, kept up by [`notes`].
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Noted {
    /// Continue's: the world played last.
    Last,
    Slot(usize),
}

pub(super) fn name(i18n: &I18n, at: usize) -> String {
    i18n.fmt(front::WORLD, &[("number", &(at + 1))])
}

fn ago(i18n: &I18n, played: SystemTime, now: SystemTime) -> String {
    let since = now
        .duration_since(played)
        .unwrap_or(Duration::ZERO)
        .as_secs();
    let (key, count) = match since {
        0..60 => return i18n.get(front::PLAYED_NOW).to_string(),
        60..3_600 => (front::PLAYED_MINUTES, since / 60),
        3_600..86_400 => (front::PLAYED_HOURS, since / 3_600),
        _ => (front::PLAYED_DAYS, since / 86_400),
    };
    i18n.count(key, count, &[])
}

/// How a seed is shown: the hex the default reads as, `5EED0001`.
fn seed(seed: u32) -> String {
    format!("{seed:08X}")
}

pub(super) fn said(noted: Noted, kept: &Kept, i18n: &I18n, now: SystemTime) -> String {
    let at = match noted {
        Noted::Last => kept.last(),
        Noted::Slot(at) => Some(at),
    };
    let played = at.and_then(|at| Some((at, kept.0.get(at).copied()??)));
    match (noted, played) {
        (_, None) => i18n.get(front::SLOT_EMPTY).to_string(),
        (Noted::Last, Some((at, played))) => i18n.fmt(
            front::CONTINUE_NOTE,
            &[
                ("world", &name(i18n, at)),
                ("when", &ago(i18n, played, now)),
            ],
        ),
        (Noted::Slot(at), Some((_, played))) => match kept.1.get(at).copied().flatten() {
            None => ago(i18n, played, now),
            Some(made) if !made.here => i18n.get(front::SLOT_REGENERATED).to_string(),
            Some(made) => i18n.fmt(
                front::SLOT_SEED,
                &[
                    ("when", &ago(i18n, played, now)),
                    ("seed", &seed(made.seed)),
                ],
            ),
        },
    }
}

pub(super) fn notes(kept: Res<Kept>, i18n: Res<I18n>, mut texts: Query<(&Noted, &mut Text)>) {
    if texts.is_empty() {
        return;
    }
    let now = SystemTime::now();
    for (noted, mut text) in &mut texts {
        let want = said(*noted, &kept, &i18n, now);
        if text.0 != want {
            text.0 = want;
        }
    }
}

/// What Solo needs to read the slots and open one.
#[derive(SystemParam)]
pub(super) struct Worlds<'w> {
    pub(super) kept: ResMut<'w, Kept>,
    #[cfg(all(feature = "host", not(target_arch = "wasm32")))]
    key: Option<Res<'w, rareicon_server::HostKey>>,
}

impl Worlds<'_> {
    /// Leaves what is known alone where nothing can be read, which is a test.
    pub(super) fn look(&mut self) {
        #[cfg(all(feature = "host", not(target_arch = "wasm32")))]
        if let Some(saves) = self.saves() {
            let mut kept = Kept::default();
            for found in saves.kept() {
                if let Some(at) = crate::saves::SLOTS
                    .iter()
                    .position(|slot| *slot == found.slot)
                {
                    kept.0[at] = Some(found.played);
                    kept.1[at] = found.ground.map(|made| Made {
                        seed: made.seed,
                        here: made.generation == rareicon_world::realm::GENERATION,
                    });
                }
            }
            self.kept.set_if_neq(kept);
        }
    }

    pub(super) fn first_free(&self) -> usize {
        self.kept.first_free()
    }

    /// Opens slot `at` for the world about to be hosted, emptied first when
    /// `anew`; or why it cannot be, as the menu's hint.
    #[cfg_attr(
        not(all(feature = "host", not(target_arch = "wasm32"))),
        allow(unused_variables)
    )]
    pub(super) fn open(
        &self,
        at: usize,
        anew: bool,
        commands: &mut Commands,
    ) -> Result<(), &'static str> {
        #[cfg(all(feature = "host", not(target_arch = "wasm32")))]
        if let Some(saves) = self.saves() {
            use crate::saves::{SLOTS, Unopened};
            let slot = SLOTS[at];
            let told = |unopened: Unopened| match unopened {
                Unopened::Held => front::SAVE_HELD,
                Unopened::Newer => front::SAVE_NEWER,
                Unopened::Elsewhere(_) => front::SAVE_ELSEWHERE,
                Unopened::Broken(_) => front::SAVE_BROKEN,
            };
            if anew {
                saves.wipe(slot).map_err(|unopened| {
                    warn!("{slot} could not be emptied: {unopened}");
                    told(unopened)
                })?;
            }
            let shelf = saves
                .open(slot, crate::saves::ground())
                .map_err(|unopened| {
                    warn!("{slot} could not be opened: {unopened}");
                    told(unopened)
                })?;
            commands.insert_resource(crate::saves::Opened(shelf));
        }
        Ok(())
    }

    #[cfg(all(feature = "host", not(target_arch = "wasm32")))]
    fn saves(&self) -> Option<crate::saves::Saves> {
        let steam = match self.key.as_deref() {
            Some(rareicon_server::HostKey::Steam(id)) => Some(*id),
            _ => None,
        };
        crate::saves::Saves::here(steam)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_world_is_told_by_how_long_ago_it_was_played() {
        let i18n = crate::i18n::english();
        let now = SystemTime::now();
        let mut kept = Kept::default();
        assert_eq!(
            said(Noted::Slot(1), &kept, &i18n, now),
            i18n.get(front::SLOT_EMPTY)
        );
        kept.0[1] = Some(now - Duration::from_secs(3 * 3_600 + 5));
        kept.0[2] = Some(now - Duration::from_secs(2 * 86_400));
        assert_eq!(kept.last(), Some(1));
        assert_eq!(said(Noted::Slot(2), &kept, &i18n, now), "played 2 days ago");
        assert_eq!(
            said(Noted::Last, &kept, &i18n, now),
            "World 2, played 3 hours ago"
        );
    }

    #[test]
    fn a_world_says_the_seed_it_was_made_on() {
        let i18n = crate::i18n::english();
        let now = SystemTime::now();
        let mut kept = Kept::default();
        kept.0[0] = Some(now - Duration::from_secs(120));
        kept.1[0] = Some(Made {
            seed: 0x5EED_0001,
            here: true,
        });
        assert_eq!(
            said(Noted::Slot(0), &kept, &i18n, now),
            "played 2 minutes ago, seed 5EED0001"
        );
        kept.1[0] = Some(Made {
            seed: 0x5EED_0001,
            here: false,
        });
        assert_eq!(
            said(Noted::Slot(0), &kept, &i18n, now),
            i18n.get(front::SLOT_REGENERATED)
        );
    }
}
