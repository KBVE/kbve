import type { IMapObject } from '@/data/schema/IMapSchema';

export class ServiceMapDB {
	static getTypeIcon(type: string): string {
		const typeIcons: Record<string, string> = {
			tree: '\u{1F332}',
			rock: '\u{1FAA8}',
			crystal: '\u{1F48E}',
			flower: '\u{1F33B}',
			mushroom: '\u{1F344}',
			chest: '\u{1F4E6}',
			campfire: '\u{1F525}',
			portal: '\u{1F300}',
		};
		return typeIcons[type] || '\u{2753}';
	}

	static getSubKindIcon(subKind: string): string {
		const icons: Record<string, string> = {
			oak: '\u{1F333}',
			redwood: '\u{1F332}',
			copper_ore: '\u{1F7E0}',
			iron_ore: '\u{26D3}\u{FE0F}',
			gold_ore: '\u{1F4B0}',
			silver_ore: '\u{1FA99}',
			mithril_ore: '\u{1F535}',
			adamantine_ore: '\u{1F48E}',
			cobalt_ore: '\u{1F537}',
			uranium_ore: '\u{2622}\u{FE0F}',
			coal: '\u{26AB}',
			salt: '\u{1F9C2}',
			jade: '\u{1F49A}',
			ruby: '\u{2764}\u{FE0F}',
			sapphire: '\u{1F499}',
		};
		return icons[subKind] || '\u{2753}';
	}

	/** Hover text per stat row, keyed as the panel's data-tip-key. */
	static tips(o: IMapObject): Record<string, string> {
		const harvestTimeSecs = o.harvest_time_ms
			? (o.harvest_time_ms / 1000).toFixed(1)
			: '?';
		const amount = o.initial_amount ?? o.max_amount ?? 0;
		const maxAmount = o.max_amount ?? 0;
		const efficiency =
			maxAmount > 0 ? ((amount / maxAmount) * 100).toFixed(0) : '0';

		return {
			image: `Visual representation of ${o.name} - this is how it appears in-game`,
			name: `${o.name} - the display name used throughout the game`,
			type: `${o.type.toUpperCase()} - this determines how players can interact with this object`,
			sub_kind: o.sub_kind
				? `${o.sub_kind.replace(/_/g, ' ').toUpperCase()} - specific variant of this ${o.type}`
				: 'Unknown variant',
			amount: `${efficiency}% remaining - harvest before it's depleted!`,
			harvest_yield: `Yields ${o.harvest_yield ?? 0} per harvest action`,
			harvest_time: `Takes ${harvestTimeSecs}s per harvest - plan your gathering time accordingly`,
			interactable: o.interactable
				? 'Ready to harvest - start gathering resources!'
				: 'Unavailable - find another resource node',
			spawn_weight:
				o.spawn_weight !== undefined
					? `${(o.spawn_weight * 100).toFixed(0)}% spawn chance - indicates rarity in the world`
					: 'Unknown spawn chance',
			spawn_count: `~${o.spawn_count ?? '?'} nodes per map - affects resource availability`,
			footprint: `Occupies ${o.footprint_width ?? 1}\u00D7${o.footprint_height ?? 1} tiles`,
			health: `${o.max_health ?? 0} HP - can withstand significant damage before destruction`,
			construction_time: `${o.construction_time_secs ?? 0}s build time`,
			walkable: o.blocks_movement
				? 'Blocks movement - creates impassable barrier'
				: "Units can pass through - won't block movement",
			placement: o.blocks_placement
				? 'Exclusive placement - no other structures allowed here'
				: 'Allows stacking - other structures can share this space',
			technical: `Dev info: Layer=${o.sorting_layer}, PPU=${o.pixels_per_unit} - affects rendering order and quality`,
		};
	}
}
