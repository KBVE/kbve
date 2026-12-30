/**
 * Astro content collection schema for npcdb entries.
 *
 * Game-logic fields come from the proto-generated NpcSchema
 * (packages/proto-zod/src/npcdb-schema.ts).
 */
import { z } from 'astro/zod';
import {
	NpcSchema,
	NpcTypeFlagSchema,
	NpcRaritySchema,
	NpcRankSchema,
	PersonalitySchema,
	ElementSchema,
	CreatureFamilySchema,
	NpcStatsSchema,
	NpcAbilitySchema,
	ElementalAffinitySchema,
	IntentWeightSchema,
	BehaviorTraitsSchema,
	FactionInfoSchema,
	LootTableSchema,
	EquipmentLoadoutSchema,
	FlavorPoolSchema,
	SpawnRuleSchema,
	PhaseRuleSchema,
	DifficultyOverrideSchema,
	PartyScalingSchema,
	SpatialPropertiesSchema,
	InteractionFlagsSchema,
	// kbve/npc/v1 carries the shared kbve.common.v1.Extension rather than an
	// NPC-local copy, so the generated name is ExtensionSchema.
	ExtensionSchema,
	SpriteAtlasSchema,
	PetInfoSchema,
	CreatureConfigSchema,
	DailyRoutineSchema,
} from '@kbve/proto/npcdb-schema';

import { IPageKeys } from './IPageKeys';

// Re-export generated types for downstream consumers
export {
	NpcTypeFlagSchema,
	NpcRaritySchema,
	NpcRankSchema,
	PersonalitySchema,
	ElementSchema,
	CreatureFamilySchema,
	NpcStatsSchema,
	NpcAbilitySchema,
	ElementalAffinitySchema,
	IntentWeightSchema,
	BehaviorTraitsSchema,
	FactionInfoSchema,
	LootTableSchema,
	EquipmentLoadoutSchema,
	FlavorPoolSchema,
	SpawnRuleSchema,
	PhaseRuleSchema,
	DifficultyOverrideSchema,
	PartyScalingSchema,
	SpatialPropertiesSchema,
	InteractionFlagsSchema,
	ExtensionSchema,
	SpriteAtlasSchema,
	PetInfoSchema,
	CreatureConfigSchema,
	DailyRoutineSchema,
};
export type {
	Npc,
	NpcTypeFlag,
	NpcRarityValue,
	NpcRankValue,
	PersonalityValue,
	ElementValue,
	CreatureFamilyValue,
	NpcStats,
	NpcAbility,
	ElementalAffinity,
	IntentWeight,
	BehaviorTraits,
	FactionInfo,
	LootTable,
	EquipmentLoadout,
	FlavorPool,
	SpawnRule,
	PhaseRule,
	DifficultyOverride,
	PartyScaling,
	SpatialProperties,
	InteractionFlags,
	Extension,
	SpriteAtlas,
	PetInfo,
	CreatureConfig,
	DailyRoutine,
} from '@kbve/proto/npcdb-schema';

// ---------------------------------------------------------------------------
// Combined schema — proto source of truth, merged with Astro extras
// ---------------------------------------------------------------------------

export const INpcSchema = NpcSchema.merge(IPageKeys).strict();

export type INpc = z.infer<typeof INpcSchema>;
