//! What can be done to somebody or to a door from where a body stands: the
//! one rule a client builds its menu from and the authority grants an
//! attempt by, so neither end offers what the other would refuse.
//!
//! Who talks and who carries a purse is read off their `docs/npcdb` row, who
//! is hostile off its faction, and whether a door is locked off how it hangs.

use bevy_math::Vec2;

use crate::clock::WorldTime;
use crate::great_doors::DoorId;
use crate::sheet::NpcId;
use crate::thievery;

/// About two tiles: as far as a word carries, or a hand.
pub const REACH: f32 = thievery::REACH;

/// Something that can be done to a target, in the order a menu lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Interaction {
    /// Spoken to, and answered with a line of their row's.
    Talk,
    /// Bought from and sold to, at the stall they keep.
    Trade,
    /// A hand in their purse.
    Pickpocket,
    /// A locked door's lock worked.
    Lockpick,
}

impl Interaction {
    /// How far from its target a body may stand to do it, in world pixels.
    pub const fn reach(self) -> f32 {
        match self {
            Interaction::Talk | Interaction::Trade => REACH,
            Interaction::Pickpocket | Interaction::Lockpick => thievery::REACH,
        }
    }
}

/// Somebody or something reached for, as both ends know it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// Somebody, by their row, where they stand.
    Body {
        /// Their row.
        npc: NpcId,
        /// Where they stand.
        at: Vec2,
        /// Whether they are [`thievery::Wary`].
        wary: bool,
    },
    /// A door, as it hangs.
    Door {
        /// The door.
        door: DoorId,
        /// Whether it stands open.
        open: bool,
        /// Whether it is locked to a key.
        keyed: bool,
    },
}

impl Target {
    /// Whether a shut door holds against a hand: a house's when it is locked
    /// to a key, a great door whenever it is shut, which a beast's coming
    /// alone swings.
    fn locked(self) -> bool {
        match self {
            Target::Door { door, open, keyed } => {
                !open && (keyed || matches!(door, DoorId::Great(_)))
            }
            Target::Body { .. } => false,
        }
    }

    /// Whether a body at `from` reaches it to do `interaction`, `slack`
    /// further than the rule for an authority hearing a moving client.
    pub fn reached(self, interaction: Interaction, from: Vec2, now: WorldTime, slack: f32) -> bool {
        let reach = interaction.reach() + slack;
        match self {
            Target::Body { at, .. } => crate::structures::within(from, at, reach, now),
            Target::Door { door, .. } => {
                thievery::door_apart(door, from).is_some_and(|apart| apart <= reach)
            }
        }
    }
}

/// Everything `target` offers a body standing at `from`, in menu order; empty
/// when it offers nothing from there. `slack` is the authority's, and zero
/// for what a client offers.
pub fn interactions(target: Target, from: Vec2, now: WorldTime, slack: f32) -> Vec<Interaction> {
    let wanted: Vec<Interaction> = match target {
        Target::Body { npc, wary, at } => {
            let talks = crate::villagers::talks(npc);
            let trades = crate::villagers::sells(npc)
                && crate::furnished::open_stall_near(at, now).is_some();
            let purse = crate::villagers::carries_purse(npc) && !npc.is_foe() && !wary;
            [
                talks.then_some(Interaction::Talk),
                trades.then_some(Interaction::Trade),
                purse.then_some(Interaction::Pickpocket),
            ]
            .into_iter()
            .flatten()
            .collect()
        }
        Target::Door { .. } if target.locked() => vec![Interaction::Lockpick],
        Target::Door { .. } => Vec::new(),
    };
    wanted
        .into_iter()
        .filter(|interaction| target.reached(*interaction, from, now, slack))
        .collect()
}

/// Whether `target` offers `interaction` to a body at `from`, and if not,
/// what the authority tells a client that asked for it anyway.
pub fn granted(
    interaction: Interaction,
    target: Target,
    from: Vec2,
    now: WorldTime,
    slack: f32,
) -> Result<(), thievery::Refusal> {
    use thievery::Refusal;
    if interactions(target, from, now, slack).contains(&interaction) {
        return Ok(());
    }
    if !target.reached(interaction, from, now, slack) {
        return Err(Refusal::OutOfReach);
    }
    Err(match target {
        Target::Body { wary: true, .. } => Refusal::Wary,
        Target::Door { .. } => Refusal::Unlocked,
        Target::Body { .. } => Refusal::OutOfReach,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::great_doors::Hung;
    use bevy_math::IVec2;

    fn noon() -> WorldTime {
        WorldTime::from_days(1.5)
    }

    fn villager() -> NpcId {
        NpcId::of("villager")
    }

    /// A stallholder at the front of their open stall offers trade beside
    /// talk; the same body there at night, the stall shut, does not.
    #[test]
    fn a_stallholder_trades_at_their_open_stall() {
        let stall = crate::settlement::settlements()
            .iter()
            .flat_map(|settlement| settlement.props.iter())
            .find(|prop| crate::villagers::wares(prop).is_some())
            .expect("a let stall");
        let tile = crate::TILE_SIZE as f32;
        let at = (stall.at + crate::villagers::front_of(&stall.piece) * 0.95) * tile;
        let keeper = Target::Body {
            npc: NpcId::of("stallholder"),
            at,
            wary: false,
        };
        let morning = WorldTime::from_days(1.0 + 10.0 / 24.0);
        let night = WorldTime::from_days(1.0 + 23.0 / 24.0);
        assert!(interactions(keeper, at, morning, 0.0).contains(&Interaction::Trade));
        assert!(!interactions(keeper, at, night, 0.0).contains(&Interaction::Trade));
        let passer_by = Target::Body {
            npc: villager(),
            at,
            wary: false,
        };
        assert!(!interactions(passer_by, at, morning, 0.0).contains(&Interaction::Trade));
    }

    fn body(npc: NpcId, wary: bool) -> Target {
        Target::Body {
            npc,
            at: Vec2::new(4_000.0, 4_000.0),
            wary,
        }
    }

    fn beside(target: Target) -> Vec2 {
        match target {
            Target::Body { at, .. } => at + Vec2::new(10.0, 0.0),
            Target::Door { door, .. } => {
                let DoorId::House(hung) = door else {
                    unreachable!("the tests hang house doors");
                };
                let (low, high) = hung.bounds();
                (low + high) / 2.0 + Vec2::new(0.0, 6.0)
            }
        }
    }

    fn house_door(open: bool, keyed: bool) -> Target {
        Target::Door {
            door: DoorId::House(Hung {
                storey: 0,
                tile: IVec2::new(220, 140),
                along_x: true,
            }),
            open,
            keyed,
        }
    }

    #[test]
    fn a_villager_is_talked_to_and_their_purse_reached_for() {
        let them = body(villager(), false);
        assert_eq!(
            interactions(them, beside(them), noon(), 0.0),
            [Interaction::Talk, Interaction::Pickpocket]
        );
    }

    #[test]
    fn a_wary_mark_is_still_talked_to_but_offers_no_purse() {
        let them = body(villager(), true);
        assert_eq!(
            interactions(them, beside(them), noon(), 0.0),
            [Interaction::Talk]
        );
        assert_eq!(
            granted(Interaction::Pickpocket, them, beside(them), noon(), 0.0),
            Err(thievery::Refusal::Wary)
        );
    }

    #[test]
    fn a_hostile_creature_is_neither_talked_to_nor_robbed() {
        let foe = NpcId::of("goblin-general");
        assert!(foe.is_foe(), "the goblin general's row changed sides");
        let it = body(foe, false);
        assert!(interactions(it, beside(it), noon(), 0.0).is_empty());
    }

    #[test]
    fn nothing_is_offered_from_out_of_reach() {
        let them = body(villager(), false);
        let far = beside(them) + Vec2::new(REACH * 2.0, 0.0);
        assert!(interactions(them, far, noon(), 0.0).is_empty());
        assert_eq!(
            granted(Interaction::Talk, them, far, noon(), 0.0),
            Err(thievery::Refusal::OutOfReach)
        );
    }

    #[test]
    fn slack_lets_the_authority_hear_a_client_a_step_behind() {
        let them = body(villager(), false);
        let stepped = beside(them) + Vec2::new(REACH, 0.0);
        assert!(interactions(them, stepped, noon(), 0.0).is_empty());
        assert!(!interactions(them, stepped, noon(), REACH).is_empty());
    }

    #[test]
    fn only_a_locked_door_offers_its_lock() {
        let locked = house_door(false, true);
        assert_eq!(
            interactions(locked, beside(locked), noon(), 0.0),
            [Interaction::Lockpick]
        );
        for (open, keyed) in [(false, false), (true, true), (true, false)] {
            let door = house_door(open, keyed);
            assert!(
                interactions(door, beside(door), noon(), 0.0).is_empty(),
                "open {open}, keyed {keyed}"
            );
            assert_eq!(
                granted(Interaction::Lockpick, door, beside(door), noon(), 0.0),
                Err(thievery::Refusal::Unlocked)
            );
        }
    }

    #[test]
    fn a_shut_great_door_is_barred_and_an_open_one_is_not() {
        let shut = Target::Door {
            door: DoorId::Great(0),
            open: false,
            keyed: false,
        };
        let open = Target::Door {
            door: DoorId::Great(0),
            open: true,
            keyed: false,
        };
        assert!(shut.locked());
        assert!(!open.locked());
    }

    #[test]
    fn a_menu_lists_in_one_order() {
        let mut all = [
            Interaction::Lockpick,
            Interaction::Pickpocket,
            Interaction::Talk,
        ];
        all.sort();
        assert_eq!(
            all,
            [
                Interaction::Talk,
                Interaction::Pickpocket,
                Interaction::Lockpick
            ]
        );
    }
}
