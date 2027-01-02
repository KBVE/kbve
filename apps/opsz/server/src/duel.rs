//! A duel with a wild bot. The town does not wait for it: every turn is loud,
//! and a player who walks off or dies has left it.

use std::collections::HashMap;

use bevy::prelude::*;
use simgrid::proto::{self, PlayerSlot};
use simgrid::rng::{domain, mix32, stream};
use simgrid::{
    AiDifficulty, BattleAction, BattleEvent, BattleOutcome, BattleState, Combatant, EidIndex,
    Floor, GridPos, Health, MoveTarget, NpcDb, Outbound, PendingNpcChallenges, PendingPetTurns,
    PendingRosterSyncs, PetBank, PetMoves, PetRoster, PetSnapshot, PetVitals, PlayerSlotTag,
    SIM_TICK_HZ, Side, SimClock, choose_action, choose_replacement, mint_pet_from_species,
    snapshot_from_combatant,
};

use crate::bots::{WILD_WANDER, WildBot};
use crate::noise::{self, Noises};
use crate::world;

const REACH: i32 = 2;
const LEASH: i32 = 5;
const TURN_TICKS: u32 = SIM_TICK_HZ * 10;
const TICK_MS: u32 = 1000 / SIM_TICK_HZ;

pub struct Duel {
    pub state: BattleState,
    wild: Entity,
    rate: i32,
    /// Whose vitals each of the player's fighters came from.
    bots: Vec<Entity>,
    deadline: u32,
}

/// Running duels, by the player's slot.
#[derive(Resource, Default)]
pub struct Duels(pub HashMap<u16, Duel>);

/// Bots won over this tick, on their way to a roster.
#[derive(Resource, Default)]
pub struct Won(Vec<(PlayerSlot, PetSnapshot)>);

#[allow(clippy::too_many_arguments)]
pub fn begin(
    clock: Res<SimClock>,
    db: Res<NpcDb>,
    index: Res<EidIndex>,
    out: Res<Outbound>,
    bank: PetBank,
    mut asked: ResMut<PendingNpcChallenges>,
    mut duels: ResMut<Duels>,
    players: Query<(&PlayerSlotTag, &GridPos, Option<&Floor>, &PetRoster)>,
    mut wilds: Query<(&WildBot, &GridPos, &mut MoveTarget)>,
    mut commands: Commands,
) {
    for (slot, eid) in std::mem::take(&mut asked.0) {
        let Some(&wild) = index.by_eid.get(&eid.0) else {
            continue;
        };
        if duels.0.contains_key(&slot.0) {
            continue;
        }
        if duels.0.values().any(|d| d.wild == wild) {
            world::notice(&out, slot, false, "That bot is already in a duel.");
            continue;
        }
        let Some((_, at, floor, roster)) = players.iter().find(|(tag, ..)| tag.0 == slot) else {
            continue;
        };
        if floor.is_some_and(|f| f.0 != 0) {
            continue;
        }
        let Ok((bot, bot_at, mut step)) = wilds.get_mut(wild) else {
            continue;
        };
        if at.tile.chebyshev(bot_at.tile) > REACH || !world::sees(at.tile, bot_at.tile) {
            world::notice(&out, slot, false, "Get closer to it first.");
            continue;
        }
        let Some(species) = db.get(&bot.species) else {
            continue;
        };
        let Some(foe) = mint_pet_from_species(species, bot.level) else {
            continue;
        };
        let mut team: Vec<(Entity, Combatant)> = bank
            .snapshot_with_entities(roster)
            .into_iter()
            .filter(|(_, bot)| bot.vitals.hp > 0)
            .filter_map(|(e, bot)| Some((e, Combatant::from_pet(&bot, db.get(&bot.species_ref)?))))
            .collect();
        if team.is_empty() {
            world::notice(&out, slot, false, "None of your bots can fight yet.");
            continue;
        }
        let lead = roster.active.and_then(|i| roster.slots.get(i).copied());
        team.sort_by_key(|(e, _)| Some(*e) != lead);
        let (bots, team) = team.into_iter().unzip();
        let duel = Duel {
            state: BattleState::wild(
                mix32(&[0x0952, u32::from(slot.0), clock.tick]),
                team,
                Combatant::from_pet(&foe, species),
            ),
            wild,
            rate: species.pet.as_ref().map_or(0, |p| p.capture_rate),
            bots,
            deadline: clock.tick + TURN_TICKS,
        };
        step.target = None;
        commands.entity(wild).remove::<simgrid::Wander>();
        show(
            &out,
            slot,
            &duel,
            vec![said("A wild bot turns on you!")],
            clock.tick,
        );
        duels.0.insert(slot.0, duel);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn turns(
    clock: Res<SimClock>,
    out: Res<Outbound>,
    mut asked: ResMut<PendingPetTurns>,
    mut duels: ResMut<Duels>,
    mut noises: ResMut<Noises>,
    mut syncs: ResMut<PendingRosterSyncs>,
    mut won: ResMut<Won>,
    players: Query<(&PlayerSlotTag, &PetRoster)>,
    mut own: Query<(&mut PetVitals, &mut PetMoves)>,
    wilds: Query<&GridPos, With<WildBot>>,
    mut commands: Commands,
) {
    let mut chosen: HashMap<u16, BattleAction> = HashMap::new();
    for (slot, action, arg) in std::mem::take(&mut asked.0) {
        let Some(duel) = duels.0.get(&slot.0) else {
            continue;
        };
        let act = match action {
            proto::PET_ACT_MOVE if usize::from(arg) < duel.state.player.active().moves.len() => {
                BattleAction::Move { slot: arg.into() }
            }
            proto::PET_ACT_SWAP if reserve(duel, arg.into()) => {
                BattleAction::Swap { to: arg.into() }
            }
            proto::PET_ACT_RUN => BattleAction::Run,
            proto::PET_ACT_CATCH => {
                let room = players
                    .iter()
                    .any(|(tag, roster)| tag.0 == slot && PetBank::has_room(roster));
                if !room {
                    world::notice(&out, slot, false, "You have no room for another bot.");
                    continue;
                }
                BattleAction::Catch { rate: duel.rate }
            }
            _ => continue,
        };
        chosen.entry(slot.0).or_insert(act);
    }

    let mut over = Vec::new();
    for (&key, duel) in &mut duels.0 {
        let slot = PlayerSlot(key);
        let late = clock.tick >= duel.deadline;
        let mut told = Vec::new();
        let mine = match chosen.remove(&key) {
            Some(act) => act,
            None if late => {
                told.push(said("Too slow: your bot chose for itself."));
                let mut rng = stream(duel.state.root, domain::PETBATTLE, &[duel.state.turn, 1]);
                choose_action(&duel.state, Side::Player, AiDifficulty::Dumb, &mut rng)
            }
            None => continue,
        };
        let mut rng = stream(duel.state.root, domain::PETBATTLE, &[duel.state.turn, 2]);
        let theirs = choose_action(&duel.state, Side::Enemy, AiDifficulty::Greedy, &mut rng);
        let mut events = duel.state.resolve_turn(mine, theirs);
        if duel.state.needs_replacement(Side::Player) {
            let to = choose_replacement(&duel.state, Side::Player, AiDifficulty::Greedy);
            events.extend(duel.state.resolve_replacement(Side::Player, to));
        }
        told.extend(
            events
                .iter()
                .filter_map(|e| words(&duel.state, e))
                .map(said),
        );
        duel.deadline = clock.tick + TURN_TICKS;
        if let Ok(at) = wilds.get(duel.wild) {
            noises.make(at.tile, noise::DUEL);
        }

        for (bot, fighter) in duel.bots.iter().zip(&duel.state.player.team) {
            if let Ok((mut vitals, mut moves)) = own.get_mut(*bot) {
                vitals.hp = fighter.hp;
                for (kept, spent) in moves.0.iter_mut().zip(&fighter.moves) {
                    if kept.ability_id == spent.data.id {
                        kept.pp = spent.pp;
                    }
                }
            }
        }
        syncs.0.insert(slot);

        if duel.state.outcome == BattleOutcome::Caught {
            won.0
                .push((slot, snapshot_from_combatant(duel.state.enemy.active())));
        }
        show(&out, slot, duel, told, clock.tick);
        if duel.state.outcome != BattleOutcome::Ongoing {
            over.push(key);
        }
    }
    for key in over {
        if let Some(duel) = duels.0.remove(&key) {
            part(&mut commands, &duel, &wilds);
        }
    }
}

pub fn keep(
    mut won: ResMut<Won>,
    mut bank: PetBank,
    mut syncs: ResMut<PendingRosterSyncs>,
    mut players: Query<(&PlayerSlotTag, &mut PetRoster)>,
) {
    for (slot, bot) in std::mem::take(&mut won.0) {
        if let Some((_, mut roster)) = players.iter_mut().find(|(tag, _)| tag.0 == slot) {
            bank.add(&mut roster, bot);
            syncs.0.insert(slot);
        }
    }
}

/// Ends the duels of players who left, died or walked off.
pub fn watch(
    clock: Res<SimClock>,
    out: Res<Outbound>,
    mut duels: ResMut<Duels>,
    players: Query<(&PlayerSlotTag, &GridPos, Option<&Floor>, &Health)>,
    wilds: Query<&GridPos, With<WildBot>>,
    mut commands: Commands,
) {
    duels.0.retain(|&key, duel| {
        let stays = players
            .iter()
            .find(|(tag, ..)| tag.0.0 == key)
            .zip(wilds.get(duel.wild).ok())
            .is_some_and(|((_, at, floor, hp), wild)| {
                floor.is_none_or(|f| f.0 == 0) && hp.hp > 0 && at.tile.chebyshev(wild.tile) <= LEASH
            });
        if !stays {
            duel.state.outcome = BattleOutcome::Fled;
            let gone = vec![said("You left the duel.")];
            show(&out, PlayerSlot(key), duel, gone, clock.tick);
            part(&mut commands, duel, &wilds);
        }
        stays
    });
}

fn part(commands: &mut Commands, duel: &Duel, wilds: &Query<&GridPos, With<WildBot>>) {
    let Ok(at) = wilds.get(duel.wild) else {
        return;
    };
    let mut wild = commands.entity(duel.wild);
    match duel.state.outcome {
        BattleOutcome::PlayerWon | BattleOutcome::Caught => wild.despawn(),
        _ => {
            wild.insert(simgrid::Wander::new(at.tile, WILD_WANDER.0, WILD_WANDER.1));
        }
    }
}

fn reserve(duel: &Duel, to: usize) -> bool {
    let side = &duel.state.player;
    to != side.active && side.team.get(to).is_some_and(Combatant::is_alive)
}

fn show(
    out: &Outbound,
    slot: PlayerSlot,
    duel: &Duel,
    events: Vec<proto::PetBattleWireEvent>,
    now: u32,
) {
    let on = duel.state.outcome == BattleOutcome::Ongoing;
    let team = |side: Side| {
        duel.state
            .side(side)
            .team
            .iter()
            .map(|c| proto::PetBattler {
                species_ref: c.species_ref.clone(),
                nickname: c.nickname.clone(),
                level: c.level,
                hp: c.hp,
                max_hp: c.max_hp,
            })
            .collect()
    };
    let moves = duel.state.player.active().moves.iter().enumerate();
    let view = proto::PetBattleState {
        player: team(Side::Player),
        enemy: team(Side::Enemy),
        p_active: duel.state.player.active as u8,
        e_active: duel.state.enemy.active as u8,
        moves: moves
            .map(|(i, m)| proto::PetMoveOption {
                slot: i as u8,
                name: m.data.id.clone(),
                element: format!("{:?}", m.data.element),
                category: m.data.category as u8,
                power: m.data.power,
                accuracy: (m.data.accuracy * 100.0).round() as u32,
                pp: m.pp,
                max_pp: m.max_pp,
            })
            .collect(),
        events,
        outcome: format!("{:?}", duel.state.outcome),
        awaiting: on,
        can_run: on,
        phase: if on { "action" } else { "over" }.into(),
        deadline_ms: duel.deadline.saturating_sub(now) * TICK_MS,
        opponent: "Wild bot".into(),
        can_catch: on,
    };
    world::tell(out, proto::EPHEMERAL_PET_BATTLE_STATE, slot, &view);
}

fn said(text: impl Into<String>) -> proto::PetBattleWireEvent {
    proto::PetBattleWireEvent {
        kind: proto::PB_INFO,
        side: 0,
        value: 0,
        hp: 0,
        flag: 0,
        text: text.into(),
    }
}

fn words(state: &BattleState, event: &BattleEvent) -> Option<String> {
    use BattleEvent as E;
    let who = |side: &Side| match side {
        Side::Player => "Your bot",
        Side::Enemy => "The wild bot",
    };
    Some(match event {
        E::Used { side, move_id, .. } => {
            format!("{} uses {}.", who(side), move_id.replace('-', " "))
        }
        E::Damage { dmg, crit, .. } => {
            format!("{dmg} damage{}", if *crit { ", critical!" } else { "." })
        }
        E::Miss { side } => format!("{} misses.", who(side)),
        E::NoPp { side } => format!("{} has no charge left for that.", who(side)),
        E::Paralyzed { side } => format!("{} is seized up.", who(side)),
        E::StatusApplied { side, status } => format!("{}: {status:?}.", who(side)),
        E::StatusDamage { side, dmg, .. } => format!("{} loses {dmg}.", who(side)),
        E::StatStage { side, stat, stages } => format!("{}: {stat:?} {stages:+}.", who(side)),
        E::SwapIn { side, to } => {
            format!("{} steps in.", state.side(*side).team.get(*to)?.nickname)
        }
        E::Healed { side, heal, .. } => format!("{} mends {heal}.", who(side)),
        E::Faint { side } => format!("{} breaks down!", who(side)),
        E::Caught { nickname } => format!("{nickname} is yours now."),
        E::CatchFailed { .. } => "It shakes off the override.".into(),
        E::Outcome(BattleOutcome::PlayerWon) => "You won.".into(),
        E::Outcome(BattleOutcome::PlayerLost) => "You lost.".into(),
        E::Outcome(BattleOutcome::Fled) => "You got away.".into(),
        E::Outcome(_) => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{Town, town};
    use simgrid::proto::{EntityId, Input, Tile};

    fn facing_off() -> (Town, Entity, Entity) {
        let mut town = town(0);
        let player = town.player(20, 15);
        town.run(3);
        let world = town.app.world_mut();
        let mut wilds = world.query_filtered::<Entity, With<WildBot>>();
        let wild = wilds.iter(world).next().expect("a wild bot");
        world
            .entity_mut(wild)
            .insert(GridPos::at(Tile::new(21, 15)));
        let npc = EntityId(wild.index_u32());
        town.send(Input::ChallengeNpc { npc });
        town.run(1);
        assert_eq!(town.app.world().resource::<Duels>().0.len(), 1);
        (town, player, wild)
    }

    fn act(town: &mut Town, action: u8) {
        town.send(Input::PetTurn { action, arg: 0 });
        town.run(1);
    }

    #[test]
    fn a_duel_is_fought_to_its_end_and_leaves_its_marks() {
        let (mut town, player, wild) = facing_off();
        for _ in 0..200 {
            if town.app.world().resource::<Duels>().0.is_empty() {
                break;
            }
            act(&mut town, proto::PET_ACT_MOVE);
        }
        assert!(town.app.world().resource::<Duels>().0.is_empty());
        let roster = town.app.world().get::<PetRoster>(player).unwrap();
        let bot = town.app.world().get::<PetVitals>(roster.slots[0]).unwrap();
        let wild_stands = town.app.world().get_entity(wild).is_ok();
        assert_eq!(wild_stands, bot.hp <= 0, "one of them broke down");
        assert!(bot.hp < bot.max_hp);
    }

    #[test]
    fn a_wild_bot_can_be_won_over() {
        for _ in 0..20 {
            let (mut town, player, wild) = facing_off();
            while !town.app.world().resource::<Duels>().0.is_empty() {
                act(&mut town, proto::PET_ACT_CATCH);
            }
            if town
                .app
                .world()
                .get::<PetRoster>(player)
                .unwrap()
                .slots
                .len()
                == 2
            {
                assert!(town.app.world().get_entity(wild).is_err());
                return;
            }
        }
        panic!("twenty duels and never once");
    }

    #[test]
    fn walking_off_ends_it_and_the_bot_stays() {
        let (mut town, player, wild) = facing_off();
        let mut at = town
            .app
            .world_mut()
            .get_mut::<simgrid::FloatMove>(player)
            .unwrap();
        at.body.x = 2.0;
        town.run(2);
        assert!(town.app.world().resource::<Duels>().0.is_empty());
        assert!(town.app.world().get::<simgrid::Wander>(wild).is_some());
    }

    #[test]
    fn a_duel_does_not_wait_for_an_idle_player() {
        let (mut town, ..) = facing_off();
        town.run(TURN_TICKS + 1);
        let duels = &town.app.world().resource::<Duels>().0;
        assert!(duels.values().all(|d| d.state.turn > 0));
    }
}
