pub mod arpg_dungeon;
pub mod battle;
pub mod battle_ai;
pub mod biome;
pub mod blackjack;
pub mod combat;
pub mod data;
pub mod dungeon;
pub mod evolve;
pub mod float_move;
pub mod genes;
pub mod grid;
pub mod heightfield;
#[cfg(feature = "server")]
pub mod net;
#[cfg(feature = "server")]
pub mod net_udp;
pub mod pets;
pub mod progress;
pub mod proto;
pub mod registry;
pub mod rng;
pub mod roster;
pub mod shop;
pub mod sim;
pub mod spells;
pub mod trade;

#[cfg(feature = "supabase-auth")]
pub mod auth;

pub use battle::{
    BattleAction, BattleEvent, BattleOutcome, BattleSide, BattleState, Combatant, Effectiveness,
    Element, MoveCategory, MoveData, PetStatus, Side, StatId, defense_multiplier, expected_damage,
    friendship_multiplier, type_multiplier,
};
pub use battle_ai::{AiDifficulty, choose_action, choose_replacement};
pub use blackjack::{TableDef, Tables};
pub use data::{ItemDb, ItemDef, KindRegistry, NpcDb, NpcDef};
pub use evolve::{EvolutionResult, evolution_for, evolution_items, evolve_pet};
pub use genes::{GeneStat, IV_MAX, Nature, PetGender, PetGenes};
pub use grid::{
    FloatMove, Floor, GridPos, MoveSpeed, MoveTarget, StairGrace, StairLink, Stairs, WalkableMap,
};
#[cfg(feature = "server")]
pub use net::{ServerState, router};
#[cfg(feature = "server")]
pub use net_udp::UdpLane;
pub use pets::{
    FRIENDSHIP_DEVOTED, FRIENDSHIP_ON_FAINT, FRIENDSHIP_PER_LEVEL, FRIENDSHIP_PER_WIN,
    PET_MOVE_SLOTS, PET_NICKNAME_MAX, PET_ROSTER_MAX, PendingPets, PendingRosterSyncs, Pet,
    PetBank, PetFriendship, PetId, PetMoveSlot, PetMoves, PetNickname, PetProgress, PetRef,
    PetRoster, PetSnapshot, PetVitals, clear_pending_pets, flush_roster_syncs,
    mint_pet_from_species, mint_pet_id, mint_pet_with_genes, move_slot_from_species,
    sanitize_nickname, send_roster_sync, snapshot_from_combatant, to_roster_sync,
};
pub use progress::{
    BaseStats, GrowthRate, GrowthResult, PET_LEVEL_MAX, PendingPetXp, PetXpAward, grow_pet,
    moves_learned_between, xp_yield,
};
pub use proto::{
    DUEL_PROMPT_ACCEPTED, DUEL_PROMPT_DECLINED, DUEL_PROMPT_EXPIRED, DUEL_PROMPT_OFFER,
    DUEL_PROMPT_SENT, DuelPrompt, EPHEMERAL_DUEL_PROMPT, EPHEMERAL_PET_NOTICE, PetNotice,
};
pub use roster::{Roster, SlotInput};
pub use sim::{
    Aggro, AggroSpec, BUSH_DENSITY_PER_MILLE, BUSH_REF, BUSH_VARIANTS, Blocker, BuffEffects,
    BuffSpec, BushState, CombatStats, ConsumableEffects, Defense, DeployableSpec, Deployables,
    EidIndex, EntityKind, EnvObject, EnvOpts, EnvPersistSink, EquipBonus, EquipmentEffects,
    Equipped, FurnitureRot, HazardZone, HealAura, Health, InSpaceFlag, IntentBuffer, Inventory,
    Invulnerable, ItemPrices, ItemStack, Loot, ManaAura, MoveProfile, NpcLevel, NpcSpec, Outbound,
    PendingDuelOps, PendingNpcChallenges, PendingPetBattles, PendingPetTurns, PendingPilotOps,
    PersistedEnvLog, PersistedEnvObject, PilotOp, Piloting, PlacedBy, PlayerPersistSink,
    PlayerSlotTag, PlayerStore, RespawnOnDeath, ReturnedFromInstance, SIM_TICK_HZ, SavedPlayer,
    ShopStock, SimClock, SimConfig, SimSeed, SimSet, SpawnedSlots, StatusEffect, StatusEffects,
    TREE_DENSITY_PER_MILLE, TREE_REF, TREE_VARIANTS, Terrain, TreeState, Wander, XpState,
    build_app, bush_at, ground_item_bundle, ground_item_bundle_stack, has_clearance, level_attack,
    level_max_hp, mint_item_id, run_sim_loop, spawn_bush, spawn_env_object, spawn_npc_from_spec,
    spawn_tree, tree_at, xp_to_next,
};
