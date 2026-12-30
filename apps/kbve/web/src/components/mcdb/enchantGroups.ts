export type EnchantGroup =
	| 'armor'
	| 'weapon'
	| 'tool'
	| 'ranged'
	| 'fishing'
	| 'treasure'
	| 'curse';

export interface EnchantGroupInput {
	targets: string[];
	treasure: boolean;
	curse: boolean;
}

const ARMOR_TARGETS = new Set([
	'armor',
	'armor_head',
	'armor_chest',
	'armor_legs',
	'armor_feet',
	'wearable',
]);

export function enchantGroups(e: EnchantGroupInput): EnchantGroup[] {
	const out: EnchantGroup[] = [];
	const has = (pred: (t: string) => boolean) => e.targets.some(pred);
	if (has((t) => ARMOR_TARGETS.has(t))) out.push('armor');
	if (has((t) => t === 'weapon' || t === 'mace')) out.push('weapon');
	if (has((t) => t === 'digger' || t === 'breakable')) out.push('tool');
	if (has((t) => t === 'bow' || t === 'crossbow' || t === 'trident'))
		out.push('ranged');
	if (e.targets.includes('fishing_rod')) out.push('fishing');
	if (e.treasure) out.push('treasure');
	if (e.curse) out.push('curse');
	return out;
}
