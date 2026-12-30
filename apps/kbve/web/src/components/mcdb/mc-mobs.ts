import { getCollection } from 'astro:content';
import { MCMobSchema, type MCMob } from '@/data/schema';

export interface MobIndex {
	mobs: MCMob[];
	bySpawnEgg: Map<string, MCMob>;
	droppedBy: Map<string, MCMob[]>;
	refHref: (ref: string) => string;
}

let cached: Promise<MobIndex> | undefined;

/** Every mob record, plus the joins item and block pages need; built once per build. */
export function mobIndex(): Promise<MobIndex> {
	cached ??= build();
	return cached;
}

async function build(): Promise<MobIndex> {
	const entries = await getCollection('docs');
	const items = new Set<string>();
	const blocks = new Set<string>();
	const mobs: MCMob[] = [];
	for (const entry of entries) {
		const id = entry.id.replace(/\.mdx?$/, '');
		if (id.startsWith('mc/items/')) items.add(id.slice(9));
		else if (id.startsWith('mc/blocks/')) blocks.add(id.slice(10));
		const raw = (entry.data as { mc_mob?: unknown }).mc_mob;
		if (raw === undefined) continue;
		const parsed = MCMobSchema.safeParse(raw);
		if (parsed.success) mobs.push(parsed.data);
	}
	mobs.sort((a, b) => a.display_name.localeCompare(b.display_name));

	const bySpawnEgg = new Map<string, MCMob>();
	const droppedBy = new Map<string, MCMob[]>();
	for (const mob of mobs) {
		if (mob.spawn_egg) bySpawnEgg.set(mob.spawn_egg, mob);
		for (const ref of new Set((mob.drops ?? []).map((d) => d.ref))) {
			const list = droppedBy.get(ref) ?? [];
			list.push(mob);
			droppedBy.set(ref, list);
		}
	}

	const refHref = (ref: string): string => {
		const slug = ref.replace(/_/g, '-');
		if (!items.has(slug) && blocks.has(slug)) return `/mc/blocks/${slug}/`;
		return `/mc/items/${slug}/`;
	};

	return { mobs, bySpawnEgg, droppedBy, refHref };
}

export const mobHref = (mob: Pick<MCMob, 'slug'>): string =>
	`/mc/mobs/${mob.slug}/`;

export const refLabel = (ref: string): string => ref.replace(/_/g, ' ');

export function spanText(span?: { min: number; max: number }): string {
	if (!span) return '';
	return span.min === span.max ? `${span.min}` : `${span.min}–${span.max}`;
}
