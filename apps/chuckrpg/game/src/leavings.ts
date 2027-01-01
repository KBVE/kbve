/** What lies on one of the dead: what is their own still, and what the player put there. */
import { own, type Pack, type Ref, type Some } from './pack';
import { draws } from './piles';
import { tally } from './tally';

const borne = (pack: Pack): Some[] => pack.grid.placed.map(({ item }) => ({ ref: item.item_ref as Ref, count: item.count, ...own(item) }));

/** What is their own still. Of two that are alike the player's goes first, as the tally tells it. */
export function theirs(pack: Pack): Some[] {
	const all = borne(pack);
	if (!pack.theirs) return tally.parted(pack.pile, all).filter(({ pile }) => !pile);
	return pack.theirs.map((some) => ({ ...some, count: draws(all, some, some.count, true) })).filter(({ count }) => count);
}

/** What the player put there. */
export function put(pack: Pack): Some[] {
	const all = borne(pack);
	for (const some of theirs(pack)) draws(all, some, some.count, true);
	return all.filter(({ count }) => count);
}

/** Notes what is their own, before something like it is put there. */
export const notes = (pack: Pack): void => void (pack.theirs = theirs(pack));

/** Takes what is just like one off the body, wherever on it that lies. Returns how many there were. */
export function scraps(pack: Pack, some: Some): number {
	let left = some.count;
	for (const laid of pack.grid.placed.filter(({ item }) => item.item_ref === some.ref).sort((a, b) => a.item.count - b.item.count)) {
		const n = draws([{ ref: some.ref, count: laid.item.count, ...own(laid.item) }], some, left, true);
		left -= n;
		if (!(laid.item.count -= n)) pack.scrap(laid);
	}
	return some.count - left;
}

/** Has up to so many of what is their own be gone, `like` one if that is given, and last what there was no room for. Returns how many were. */
export function strip(pack: Pack, ref: string, count: number, like?: Some): number {
	const has = theirs(pack);
	let left = count;
	for (const some of has.filter((s) => s.ref === ref && (!like || draws([{ ...s }], like, 1, true)))) {
		const n = scraps(pack, { ...some, count: Math.min(left, some.count) });
		[some.count, left] = [some.count - n, left - n];
	}
	if (pack.theirs) pack.theirs = has.filter(({ count }) => count);
	for (const some of pack.lacks.filter((s) => s.ref === ref)) {
		const n = Math.min(left, some.count);
		[some.count, left] = [some.count - n, left - n];
	}
	pack.lacks = pack.lacks.filter(({ count }) => count);
	return count - left;
}
