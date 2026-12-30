import { getCollection } from 'astro:content';
import type { INpc } from '@/data/schema';

// The rows as written, for search; a decoder wants /api/registry/npcdb.
export const GET = async () => {
	const npcEntries = (await getCollection('npcdb')).filter(
		(entry: { id: string; data: Record<string, unknown> }) =>
			!entry.id.endsWith('index.mdx') && entry.data.drafted !== true,
	);

	const npcs: INpc[] = [];
	const index: Record<string, number> = {};

	for (const entry of npcEntries) {
		const { id, ref, name } = entry.data;
		if (!id || !ref || !name) continue;

		const npc = entry.data as INpc;

		const idx = npcs.length;
		npcs.push(npc);

		index[id] = idx;
		index[ref] = idx;
		index[name] = idx;
	}

	validateNpcUniqueness(npcs);

	return new Response(JSON.stringify({ npcs, index }), {
		headers: {
			'Content-Type': 'application/json',
		},
	});
};

function validateNpcUniqueness(npcs: INpc[]) {
	const seenIds = new Set<string>();
	const seenRefs = new Set<string>();
	const seenNames = new Set<string>();

	for (const npc of npcs) {
		if (seenIds.has(npc.id)) {
			throw new Error(`Duplicate NPC id detected: ${npc.id}`);
		}
		if (seenRefs.has(npc.ref)) {
			throw new Error(`Duplicate NPC ref detected: ${npc.ref}`);
		}
		if (seenNames.has(npc.name)) {
			throw new Error(`Duplicate NPC name detected: ${npc.name}`);
		}
		seenIds.add(npc.id);
		seenRefs.add(npc.ref);
		seenNames.add(npc.name);
	}
}
