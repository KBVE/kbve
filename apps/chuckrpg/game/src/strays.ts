/** What of the player's lies where neither the pack nor the zone has count of it, and so may be what they gave in a trade. */
import type { Game } from './game';
import { expired } from './loot';
import { ARROW, BROKEN, TORCH, heldOf, own, type Pack, type Ref, type Some } from './pack';
import type { HeldItem } from './rows';
import type { Save } from './save';

/** One pile, which can be made into another, or into none of it. */
export interface Stray {
	some: Some;
	/** What it is called, if the player laid it for themselves alone. */
	pile?: string;
	/** Whether it came out of a place, or is no more than what the zone may not have as laid. */
	from?: boolean;
	/** Whether it has neither a name nor a place it came from. */
	loose?: boolean;
	/** Whether one of the dead has it on them, or a foe in hand: not all of that need be the player's. */
	worn?: boolean;
	be(some: Some | null): void;
	/** Has it lie there without a name. */
	frees(): void;
}

const some = (item: HeldItem): Some => ({ ref: item.item_ref as Ref, count: item.count, ...own(item) });

/** Puts one in the place of another in a list, or nothing. */
function puts<T>(all: T[], was: T, is: T | null): void {
	const n = all.indexOf(was);
	if (n >= 0) all.splice(n, 1, ...(is ? [is] : []));
	else if (is) all.push(is);
}

/** Those of a list as a save has it. */
export const listed = (all: Save['drops'] = []): Stray[] =>
	all.filter((one) => !expired(one, one.lain)).map((one) => ({
		pile: one.pile,
		loose: !one.pile && !one.from,
		frees: () => void delete one.pile,
		from: !!one.from || one.ref === TORCH || one.ref === ARROW || one.ref === BROKEN,
		some: { ref: one.ref, count: one.count ?? 1, ...own(one as Some) },
		be: (is) => puts(all, one, is && (one = { ...is, ...(one.pile && { pile: one.pile }), ...(one.from && { from: one.from }), ...(one.lain && { lain: one.lain }), at: one.at })),
	}));

/** All there are in play. `carries` is what everyone who can be searched has on them. */
export function strays({ aside, lies, pack }: Pick<Game, 'aside' | 'lies' | 'pack'>, carries: readonly Pack[]): Stray[] {
	const counted = new Set<unknown>(Object.values(pack.kept.grids));
	return [
		...Object.values(lies).flatMap(({ arrows, brands, dropped, drops, lain }) => [
			...drops.items.filter((one) => !one.of && !one.barred && !expired(one, drops.lain(one))).map((one): Stray => ({ pile: one.pile, loose: !one.pile && !one.from, frees: () => void delete one.pile, from: !!one.from, some: { ref: one.ref, count: one.count, ...own(one) }, be: (is) => puts(drops.items, one, is && (one = { ...one, print: undefined, wear: undefined, sigil: undefined, ...is })) })),
			...(arrows?.list ?? []).filter(({ of }) => !of).map((one): Stray => ({ pile: one.pile, loose: !one.pile, frees: () => void delete one.pile, from: true, some: { ref: one.broken ? BROKEN : ARROW, count: 1 }, be: () => void arrows.take(one) })),
			...(brands?.all ?? []).filter(({ of, pile }) => !of && pile).map((one): Stray => ({ pile: one.pile, worn: !!one.holder, frees: () => void delete one.pile, from: true, some: { ref: TORCH, count: 1 }, be: () => void (one.holder || brands.remove(one)) })),
			...dropped.map((one): Stray => ({
				pile: one.pile,
				frees: () => void delete one.pile,
				some: some(one.item),
				be(is) {
					if (is) return void (one.item = heldOf(is));
					one.mesh.removeFromParent();
					one.mesh.material.dispose();
					puts(dropped, one, null);
				},
			})),
			...listed(lain?.()),
		]),
		...listed(aside?.drops),
		...[...new Set(carries)].filter((of) => of && !counted.has(of.grid)).flatMap((of) => of.grid.placed.map((laid): Stray => ({ pile: of.pile, worn: true, frees: () => {}, some: some(laid.item), be: (is) => void (is ? (laid.item = heldOf(is)) : of.scrap(laid)) }))),
	];
}
