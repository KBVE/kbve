import { loadNpcs, getNpc, type Npc, type NpcStats } from '@kbve/npcdb';

// cryptothrone's view of the shared npcdb. There is ONE npcdb type — the
// proto-generated `Npc` from the @kbve/npcdb barrel; this module only adds the
// thin, game-specific lookups cryptothrone needs. No bespoke NPC type lives
// here anymore.

export type { Npc, NpcStats } from '@kbve/npcdb';

export function getNpcEntry(ref: string): Npc | undefined {
	return getNpc(ref);
}

export function getAllNpcEntries(): Npc[] {
	return loadNpcs();
}

export function getNpcStats(ref: string): NpcStats | undefined {
	return getNpc(ref)?.stats;
}

export function isHostileRef(ref: string): boolean {
	return getNpc(ref)?.faction?.faction_id === 'hostile';
}

/**
 * First greeting line authored on the npcdb entry, if any.
 *
 * Reads `flavor_text`: a trigger-keyed pool of interchangeable lines is what
 * FlavorPool is, so the separate `dialogue` list folded into it. `greeting` is
 * the trigger those entries were authored with; `greet` is the spelling
 * kbve/npc/v1 documents, so both are accepted.
 */
export function getGreetingLine(ref: string): string | undefined {
	const greeting = getNpc(ref)?.flavor_text?.find(
		(d) => d.trigger === 'greeting' || d.trigger === 'greet',
	);
	return greeting?.messages?.[0];
}
