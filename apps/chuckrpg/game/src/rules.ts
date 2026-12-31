import { FEE } from './altar';
import { STARTER, kit } from './belongings';
import { BAGS, laidOut } from './bags';
import { CLERK, SELLS } from './clerk';
import { posted } from './contract';
import { gives, teaches } from './craft';
import { STABLE } from './horse';
import { cost } from './machinery';
import { ARROW, BOW, PHOTO, PORTRAIT, Pack, ROWS, kind, size, slot, type Ref } from './pack';
import { HUNG } from './painting';
import { PRINTS } from './polaroid';
import { itemdb, npcdb, professiondb } from './rows';
import { DEED } from './saddle';
import { PURSE, offered, price, shopOf, type Keeper } from './shop';
import { actions, needs, type Skill } from './skill';
import { BREAKS, isSigil } from './sigil';
import { opened } from './smithing';
import { BELOW, bounties, contracts, growths, lodes } from './sources';

/** `QUIVER` in game.ts. */
export const ARROWS = 20;
/** What something worn counts for that no row has a price of. */
const UNPRICED = 40;

/** How many there are of each thing that differs by its print: photographs, paintings, and the horses that deeds are for. */
export const PICTURES: Partial<Record<Ref, number>> = { [PHOTO]: PRINTS.length, [PORTRAIT]: HUNG, [DEED]: STABLE };

type Counts = Record<string, number>;
interface Sold {
	wares: Counts;
	/** What is paid for one. */
	pays: Counts;
}

const skills = Object.keys(professiondb) as Skill[];
const refs = Object.keys(itemdb) as Ref[];

/** What one counts for: the most that is paid for it, or what is in it. */
function worth(ref: Ref): number {
	const within = opened(ref);
	return Math.max(offered({ buys: [ref] }, ref) || (price(ref) || !(slot(ref) || kind(ref).container) ? 1 : UNPRICED), within ? within.count * worth(within.ref) : 0);
}

function items() {
	return Object.fromEntries(
		refs.map((ref) => {
			const [w, h] = size(ref);
			const [holds, within] = [kind(ref).container?.added_slots, opened(ref)];
			// As `most` in pack.ts has it.
			const stack = kind(ref).max_stack ?? kind(ref).stacking?.pack_max ?? 1;
			return [ref, { stack, cells: w * h, worth: worth(ref), ...(holds && { holds }), ...(within && { opens: [within.ref, within.count] }), ...(PICTURES[ref] && { prints: PICTURES[ref] }), ...(isSigil(ref) && { sigil: true }) }];
		}),
	);
}

function shops(): Record<string, Sold> {
	const keepers = (Object.keys(npcdb) as (keyof typeof npcdb)[]).filter((row) => (npcdb[row] as { extensions?: readonly { key: string }[] }).extensions?.some((e) => e.key === 'chuckrpg.wares')) as Keeper[];
	const all = keepers.map((row): [string, Sold] => {
		const shop = shopOf(row);
		return [row, { wares: Object.fromEntries(shop.wares.map(({ ref }) => [ref, price(ref)])), pays: Object.fromEntries(shop.buys.map((ref) => [ref, offered(shop, ref)!])) }];
	});
	return Object.fromEntries([...all, [CLERK, { wares: Object.fromEntries(Object.values(SELLS).map((ref) => [ref, cost(ref)])), pays: {} }]]);
}

function sum(all: readonly { ref: string; count: number }[]): Counts {
	const by: Counts = {};
	for (const { ref, count } of all) if (ref in itemdb) by[ref] = (by[ref] ?? 0) + count;
	return by;
}

function works() {
	const all = skills.flatMap((skill) =>
		actions(skill).map((a) => {
			const takes = sum((a.inputs ?? []).map((i) => ({ ref: i.item_ref, count: i.quantity })));
			// A roll of 0 has all come out, and the spare one.
			const makes = sum(gives(a, professiondb[skill].max_level, () => 0));
			// What a work both takes and may give back is never given: a sigil stays on what it is bound to.
			for (const ref of Object.keys(makes)) if (ref in takes) delete makes[ref];
			return [a.ref, { skill, level: a.required_level, ...(a.outgrown_level && { outgrown: a.outgrown_level }), takes, makes, xp: teaches(a, a.required_level, true) }] as const;
		}),
	);
	const twice = all.find(([ref], i) => all.findIndex(([other]) => other === ref) !== i);
	if (twice) throw new Error(`two professions have ${twice[0]}`);
	return Object.fromEntries(all);
}

function starter(): Counts {
	const pack = new Pack();
	pack.add(BOW);
	pack.add(ARROW, ARROWS);
	pack.add('coin', PURSE);
	if (!kit(pack)) throw new Error(`${STARTER} is not put on`);
	return sum([...pack.grid.placed.map((p) => p.item), ...Object.values(pack.worn.by_slot)].map((i) => ({ ref: i.item_ref, count: i.count })));
}

/** What each bag holds: the cells of what is carried, how many places there are to wear one thing, and what it first has. */
const bags = () =>
	Object.fromEntries(
		BAGS.map((name) => {
			const { carried, worn } = laidOut(new Pack().kept, name);
			return [name, { cells: carried.grid.width * carried.grid.height, worn: worn.length, first: sum([carried, ...worn.map((w) => w.pack)].flatMap((p) => p.grid.placed.map(({ item }) => ({ ref: item.item_ref, count: item.count })))) }];
		}),
	);

/** What the zone weighs deeds by, as JSON: a line for each row. */
export function rules(): string {
	const lines = (rows: object) => `{\n${Object.entries(rows).map(([k, v]) => `\t\t${JSON.stringify(k)}: ${JSON.stringify(v)}`).join(',\n')}\n\t}`;
	const levels = Object.fromEntries(skills.map((s) => [s, Array.from({ length: professiondb[s].max_level }, (_, i) => needs(s, i + 1))]));
	const grown = growths();
	const parts = { items: lines(items()), shops: lines(shops()), works: lines(works()), levels: lines(levels), starter: JSON.stringify(starter()), cells: `${new Pack().grid.width * ROWS}`, bags: lines(bags()), below: JSON.stringify(BELOW), growths: lines(Object.fromEntries(grown)), lodes: lines(lodes(grown)), contracts: lines(contracts()), bounties: JSON.stringify(bounties()), altar: `${FEE}` };
	return `{\n${Object.entries(parts).map(([k, v]) => `\t"${k}": ${v}`).join(',\n')}\n}\n`;
}

/** The days whose contracts are baked: the first 400, and some up to 100000. */
const DAYS = [...Array.from({ length: 400 }, (_, n) => n), ...Array.from({ length: 31 }, (_, n) => 400 + Math.round((99_600 * n * n) / 900))];
/** What hangs on the board on some days, for the zone to check its own by: apps/chuckrpg/game/zone/src/posted.json. */
export const hung = (): string => `[\n${DAYS.map((day) => `\t${JSON.stringify([day, posted(day)])}`).join(',\n')}\n]\n`;
