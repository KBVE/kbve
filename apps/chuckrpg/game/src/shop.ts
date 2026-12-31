import { npcdb } from './rows';
import { kind, nameFor, Pack, type Ref } from './pack';
import type { Laid } from './grid';
import { gloss, words } from './words';

/** What a new game starts with in its purse, until coin can be had online. */
export const PURSE = 250;
/** How much of what is asked is paid back for what has no price of its own to be sold at. */
const BACK = 0.5;
/** A shop's table, which one of each of its wares must fit on. */
const TABLE = { width: 10, height: 5 };

/** Who keeps a shop, and what they sell. */
export interface Shop {
	/** Their npcdb ref. */
	ref: Keeper;
	name: string;
	/** Their name with what they are, over their table. */
	title: string;
	/** What they sell, and how many go together. */
	wares: readonly { ref: Ref; count: number }[];
	/** What they buy: their wares, and what else they list. */
	buys: readonly Ref[];
}

/** Those of npcdb who keep a shop in the valley. */
export type Keeper = 'hamlet-outfitter' | 'smith' | 'innkeeper';

/** What the herder asks for a horse. */
export const HORSE = Number(npcdb.herder.extensions.find((e) => e.key === 'chuckrpg.horse')!.value.int_value);

const shops = new Map<Keeper, Shop>();
/** A shopkeeper's shop, from the wares their row's `chuckrpg.wares` lists. */
export function shopOf(row: Keeper): Shop {
	const known = shops.get(row);
	if (known) return known;
	const { name, role, extensions } = npcdb[row] as { name: string; role?: string; extensions: readonly { key: string; value: { string_value?: string } }[] };
	const list = (key: string) => (extensions.find((e) => e.key === key)?.value.string_value ?? '').split('|').map((w) => w.trim()).filter(Boolean);
	const wares = list('chuckrpg.wares').map((w) => {
		const [ref, count = '1'] = w.split(' ');
		return { ref: ref as Ref, count: Number(count) };
	});
	const buys = [...wares.map((w) => w.ref), ...(list('chuckrpg.buys') as Ref[])];
	const missing = buys.find((w) => !kind(w));
	if (missing) throw new Error(`${row} trades in ${missing}, which psx has no row of`);
	const made = {
		ref: row,
		get name() {
			return gloss(name);
		},
		get title() {
			return role ? `${gloss(name)}, ${gloss(role)}` : gloss(name);
		},
		wares,
		buys,
	};
	shops.set(row, made);
	return made;
}

export const price = (ref: Ref): number => kind(ref).buy_price ?? 0;
/** What is paid for one, or null for what is not bought. */
export const offered = (shop: Pick<Shop, 'buys'>, ref: Ref): number | null => (shop.buys.includes(ref) ? (kind(ref).sell_price ?? Math.floor(price(ref) * BACK)) : null);

/** One of each ware laid out. */
export function stock(shop: Shop): Pack {
	const table = new Pack({ grids: { pack: { ...TABLE, placed: [] } }, worn: { by_slot: {} } });
	for (const { ref, count } of shop.wares) table.add(ref, count);
	table.news.length = 0;
	return table;
}

/** Buys what lies there on the table into the pack, all of it together. Returns what is to be told. */
export function buy(mine: Pack, laid: Laid): string {
	const { item_ref, count } = laid.item;
	const ref = item_ref as Ref;
	const name = nameFor(ref);
	const much = price(ref) * count;
	if (!mine.fits(ref)) return words('news.no_room', { item: name });
	if (!mine.pay(much)) return words('news.too_dear', { item: name, price: much });
	const told = mine.news.length;
	const left = mine.add(ref, count);
	mine.news.length = told;
	if (left) {
		for (let n = count - left; n > 0; n--) mine.take(ref);
		mine.add('coin', much);
		return words('news.no_room', { item: name });
	}
	return words('news.bought', { item: name, price: much });
}

/** Sells all of what lies in the pack, or is in the hand, to the shop. Returns what is to be told. */
export function sell(shop: Shop, mine: Pack, item: Laid['item']): { told: string; sold: boolean } {
	const ref = item.item_ref as Ref;
	const name = nameFor(ref);
	const each = offered(shop, ref);
	if (each === null) return { told: words('news.not_bought', { name: shop.name, item: name }), sold: false };
	const much = each * item.count;
	const left = mine.add('coin', much);
	if (left) {
		mine.pay(much - left);
		return { told: words('news.no_room', { item: nameFor('coin') }), sold: false };
	}
	return { told: words('news.sold', { item: name, price: much }), sold: true };
}
