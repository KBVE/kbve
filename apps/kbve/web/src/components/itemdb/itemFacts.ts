import { getCategoryNames } from '@/data/types/ItemCategoryTypes';
import { priceText } from './itemCatalog';

export interface Fact {
	label: string;
	value: string;
	href?: string;
}

/** The subset of an item the facts table reads; every field is optional so a
 *  sparse entry yields a short table, never an empty cell. */
export interface FactSource {
	type_flags?: number;
	rarity?: string;
	buy_price?: number;
	sell_price?: number;
	tradeable?: boolean;
	consumable?: boolean;
	stackable?: boolean;
	max_stack?: number;
	weight?: number;
	grid?: { width?: number; height?: number };
	level_requirement?: number;
	quest_requirement?: string;
	cooldown?: number;
	element?: string;
	action?: string;
	set_ref?: string;
	equipment?: { slot?: string; max_durability?: number | null; bonuses?: Record<string, unknown> } | null;
	bonuses?: Record<string, unknown> | null;
	ref?: string;
	id?: string;
}

export const titleCase = (v: string): string =>
	String(v ?? '')
		.replace(/[-_]/g, ' ')
		.replace(/([a-z])([A-Z])/g, '$1 $2')
		.replace(/\b\w/g, (c) => c.toUpperCase());

const num = (n: number) => (Number.isInteger(n) ? n.toLocaleString('en-US') : String(n));

export function typeNames(mask: number | undefined): string[] {
	return mask ? (getCategoryNames(mask) as string[]) : [];
}

export function buildFacts(item: FactSource): Fact[] {
	const out: Fact[] = [];
	const push = (label: string, value: string | undefined | null, href?: string) => {
		if (value) out.push(href ? { label, value, href } : { label, value });
	};

	const types = typeNames(item.type_flags);
	push('Type', types.join(', '));
	push('Rarity', titleCase(item.rarity ?? 'common'), `/itemdb/?rarity=${item.rarity ?? 'common'}`);
	if (item.equipment?.slot) push('Slot', titleCase(item.equipment.slot));
	push('Element', item.element && titleCase(item.element));
	push('Use', item.action && titleCase(item.action));
	if (item.set_ref) push('Set', titleCase(item.set_ref));

	if (item.buy_price !== undefined) push('Buy', priceText(item.buy_price));
	if (item.sell_price !== undefined) {
		const pct = item.buy_price ? ` (${Math.round((item.sell_price / item.buy_price) * 100)}%)` : '';
		push('Sell', `${priceText(item.sell_price)}${pct}`);
	}
	if (item.tradeable === false) push('Trade', 'Not tradeable');

	if (item.weight !== undefined) push('Weight', `${num(item.weight)} kg`);
	const w = item.grid?.width ?? 0;
	const h = item.grid?.height ?? 0;
	if (w && h) push('Bag space', `${w}×${h} (${w * h} cell${w * h === 1 ? '' : 's'})`);
	if (item.stackable !== undefined)
		push('Stacks', item.stackable ? (item.max_stack ? `Up to ${num(item.max_stack)}` : 'Yes') : 'No');
	if (item.consumable) push('Consumed', 'On use');

	if (item.level_requirement) push('Level', String(item.level_requirement));
	if (item.quest_requirement) push('Quest', titleCase(item.quest_requirement));
	if (item.equipment?.max_durability) push('Durability', num(item.equipment.max_durability));
	if (item.cooldown) push('Cooldown', `${num(item.cooldown)}s`);

	push('Ref', item.ref);
	return out;
}

export function buildBonuses(item: FactSource): Fact[] {
	return Object.entries({ ...(item.bonuses ?? {}), ...(item.equipment?.bonuses ?? {}) })
		.filter(([, v]) => v !== null && v !== undefined && v !== 0 && v !== '')
		.map(([k, v]) => ({
			label: titleCase(k),
			value: typeof v === 'boolean' ? (v ? 'Yes' : 'No') : typeof v === 'number' ? num(v) : String(v),
		}));
}

/** The items either side of this one in its tier, in catalog order, so a
 *  reader can walk a tier without going back to the index. */
export function neighbours<T extends { slug: string; name: string; rarity: string }>(
	rows: readonly T[],
	slug: string,
): { prev?: T; next?: T } {
	const me = rows.find((r) => r.slug === slug);
	if (!me) return {};
	const tier = rows.filter((r) => r.rarity === me.rarity).sort((a, b) => a.name.localeCompare(b.name));
	const i = tier.findIndex((r) => r.slug === slug);
	return { prev: tier[i - 1], next: tier[i + 1] };
}
