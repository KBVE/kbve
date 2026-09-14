/**
 * Astro content collection schema for dialoguedb entries.
 *
 * Game-logic fields come from the proto-generated DialogueGraphSchema
 * (packages/data/codegen/generated/dialoguedb-schema.ts).
 */
import { z } from 'astro/zod';
import {
	DialogueGraphSchema,
	DialogueNodeSchema,
	DialogueChoiceSchema,
	DialogueConditionSchema,
	DialogueEffectSchema,
	DialogueEntrySchema,
	DialogueNodeKindSchema,
	DialogueEffectKindSchema,
	QuestConditionSchema,
} from '@kbve/proto/dialoguedb-schema';

export {
	DialogueNodeSchema,
	DialogueChoiceSchema,
	DialogueConditionSchema,
	DialogueEffectSchema,
	DialogueEntrySchema,
	DialogueNodeKindSchema,
	DialogueEffectKindSchema,
	QuestConditionSchema,
};
export type {
	DialogueGraph,
	DialogueNode,
	DialogueChoice,
	DialogueCondition,
	DialogueEffect,
	DialogueEntry,
	DialogueNodeKindValue,
	DialogueEffectKindValue,
	QuestCondition,
} from '@kbve/proto/dialoguedb-schema';

export const IDialogueSchema = DialogueGraphSchema.passthrough();

export type IDialogue = z.infer<typeof IDialogueSchema>;
