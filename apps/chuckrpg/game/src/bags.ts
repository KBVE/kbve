/** What those who go with the player have of their own. The zone knows what each carries and wears as one bag. */
import { COMPANY, GEAR, THRALL, arrayed, bag, place } from './ally';
import { STABLE } from './horse';
import type { Pack, Some } from './pack';
import type { ItemsKept } from './rows';
import { DEED, TACK, hung, id, saddlebag, stock, tack, type Tack } from './saddle';
import { goes, type Place } from './trade';

const HORSES = Array.from({ length: STABLE }, (_, horse) => id(horse));
/** Every bag there is, as the save calls what is carried in it. */
export const BAGS: readonly string[] = [...COMPANY, THRALL, ...HORSES];
const TACKS = Object.keys(TACK) as Tack[];
/** The grids of a save that each is made of. */
const GRIDS = BAGS.map((name) => [name, ...(HORSES.includes(name) ? TACKS.map((on) => hung(HORSES.indexOf(name), on)) : GEAR.map((on) => place(name, on)))]);

/** A bag, with what it first comes with if it was never seen. */
export interface Bag {
	carried: Pack;
	worn: Pick<Place, 'on' | 'pack'>[];
}
export function laidOut(kept: ItemsKept, name: string): Bag {
	const horse = HORSES.indexOf(name);
	if (horse >= 0) {
		stock(kept, horse);
		return { carried: saddlebag(kept, horse), worn: TACKS.map((on) => ({ on, pack: tack(kept, horse, on) })) };
	}
	const worn = arrayed(kept, name);
	return { carried: bag(kept, name), worn: worn.map((pack, i) => ({ on: GEAR[i], pack })) };
}

/** How many there are of each thing in the `i`th bag, worn or carried. */
export function within(kept: ItemsKept, i: number, into = new Map<string, number>()): Map<string, number> {
	into.clear();
	for (const grid of GRIDS[i]) for (const laid of kept.grids[grid]?.placed ?? []) if (laid?.item) into.set(laid.item.item_ref, (into.get(laid.item.item_ref) ?? 0) + laid.item.count);
	return into;
}

/** Puts so many of something in a bag, on whoever has it if they go without. Returns how many there was no room for. */
export function stows({ carried, worn }: Bag, name: string, { ref, count, print, wear = 0, sigil }: Some): number {
	const horse = HORSES.indexOf(name);
	const which = print ?? (ref === DEED && horse >= 0 ? horse : undefined);
	const bare = worn.find(({ on, pack }) => !pack.grid.placed.length && goes(ref, on));
	const on = bare ? 1 - bare.pack.add(ref, 1, which, wear, sigil) : 0;
	return count > on ? carried.add(ref, count - on, which, wear, sigil) : 0;
}
