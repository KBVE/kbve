/** What lies for the player alone, by what each pile is called: as a sheet and the deeds have it, and as it lies there. */
import { ARROW, BROKEN, isItem, own, type Pack, type Ref, type Some } from './pack';
import type { Stray } from './strays';
import type { Deed, Sheet, Told } from './tally';

type Look = Omit<Some, 'ref' | 'count'>;
/** So many of a thing that is of a pile, and what they are like if they are not plain. */
export type Part = [pile: string, ref: string, count: number, look?: Look];

/** Whether the zone can be told of it: the page that laid it and its number there. */
export const named = (pile: string | undefined): pile is string => !!pile && /^[1-9]\d*\.[1-9]\d*$/.test(pile);
/** Whether one may be what the other was. An arrow may have broken since. */
export const broke = (is: string, was: string): boolean => is === was || (is === BROKEN && was === ARROW);
const alike = (a: Look, b: Look): boolean => (a.print ?? -1) === (b.print ?? -1) && Math.round(a.wear ?? 0) === Math.round(b.wear ?? 0) && (a.sigil ?? '') === (b.sigil ?? '');
const plain = (some: Look): boolean => alike(some, {});
/** So many of what is on a pile. */
export const partOf = (pile: string, { ref, count: _, ...look }: Some, count: number): Part => (plain(look) ? [pile, ref, count] : [pile, ref, count, look]);

/** Takes up to so many off a pile, only of the very same or whatever may have been it, and returns how many. */
export function draws(from: Some[], some: Some, count: number, very: boolean): number {
	let left = count;
	for (const is of very ? [(s: Some) => s.ref === some.ref && alike(s, some)] : [(s: Some) => s.ref === some.ref, (s: Some) => broke(some.ref, s.ref)])
		for (const has of from.filter(is)) {
			const n = Math.min(left, has.count);
			has.count -= n;
			left -= n;
		}
	return count - left;
}

export const like = ({ item, count, wear, print, sigil }: Told): Some => ({ ref: item as Ref, count, ...(wear && { wear }), ...(typeof print === 'number' && { print }), ...(sigil && { sigil: sigil as Ref }) });

/** What is on each pile by a sheet and what is still owed to it, and which of that will stand: what is taken off a pile that has not as much is refused. Null for a sheet that does not say. */
export function piled({ piles }: Sheet, owes: readonly Deed[]): { piles: Map<string, Some[]>; owes: Deed[] } | null {
	if (!piles) return null;
	const all = new Map(piles.map(({ page, number, items }) => [`${page}.${number}`, items.map(like)]));
	const stands = owes.filter(({ lain = [], again, gone }) => {
		for (const [pile, ref, count, look] of lain) all.set(pile, [...(all.get(pile) ?? []), { ref: ref as Ref, count, ...look }]);
		const off = again ?? gone;
		if (!off) return true;
		const was = structuredClone(all);
		for (const [pile, ref, count, look] of off) {
			const [from, some] = [all.get(pile) ?? [], { ref: ref as Ref, count, ...look }];
			const n = draws(from, some, count, true);
			if (n + draws(from, some, count - n, false) === count) continue;
			for (const [name, had] of was) all.set(name, had);
			return false;
		}
		return true;
	});
	return { piles: all, owes: stands };
}

/** Has no more lie there than is on the piles, and as it is there. Returns what went, what is on a pile and lies nowhere, and what was `turned` into another of its kind. */
export function sorts(strays: readonly Stray[], piles: ReadonlyMap<string, readonly Some[]>): { went: Some[]; lacks: { pile: string; some: Some }[]; turned: { some: Some }[] } {
	const left = new Map([...piles].map(([pile, all]) => [pile, all.map((some) => ({ ...some }))]));
	const all = strays.filter(({ pile }) => named(pile)).map((stray) => ({ stray, over: stray.some.count }));
	const went: Some[] = [];
	const turned: { some: Some }[] = [];
	for (const one of all) one.over -= draws(left.get(one.stray.pile!) ?? [], one.stray.some, one.over, true);
	for (const one of all) {
		const { stray, over } = one;
		const is = over === stray.some.count && !stray.worn && left.get(stray.pile!)?.find(({ ref, count }) => ref === stray.some.ref && count >= over);
		if (is) {
			went.push(stray.some);
			stray.some = { ...is, count: over };
			stray.be(stray.some);
			turned.push({ some: stray.some });
			is.count -= over;
			one.over = 0;
		} else one.over -= draws(left.get(stray.pile!) ?? [], stray.some, over, false);
	}
	for (const { stray, over } of all) {
		if (!over || stray.worn) continue;
		went.push({ ...stray.some, count: over });
		stray.some = { ...stray.some, count: stray.some.count - over };
		stray.be(stray.some.count ? stray.some : null);
	}
	return { went, lacks: [...left].flatMap(([pile, some]) => some.filter(({ count, ref }) => count && isItem(ref)).map((s) => ({ pile, some: s }))), turned };
}

/** Everything the player and their bags have, by what each is like. */
export function looks(pack: Pack): Map<string, Some> {
	const all = new Map<string, Some>();
	const put = (some: Some) => {
		const key = [some.ref, some.print ?? '', Math.round(some.wear ?? 0), some.sigil ?? ''].join(':');
		const had = all.get(key);
		if (had) had.count += some.count;
		else all.set(key, { ...some });
	};
	const grids = new Set([pack.grid, ...Object.values(pack.kept.grids ?? {}), ...(pack.offered ? [pack.offered.grid] : [])]);
	const items = [...[...grids].flatMap(({ placed }) => placed.map(({ item }) => item)), ...Object.values(pack.worn.by_slot), ...(pack.hand ? [pack.hand.item] : [])];
	for (const item of items) if (item) put({ ref: item.item_ref as Ref, count: item.count, ...own(item) });
	for (const some of [...pack.thrown, ...pack.aloft]) put({ ref: some.ref, count: some.count, ...own(some) });
	return all;
}

/** What of a change went on a pile or came off it, by what there was of it `before` and is `after`. */
export function parts(pile: string, [ref, by]: [ref: string, by: number], before: ReadonlyMap<string, Some>, after: ReadonlyMap<string, Some>): Part[] {
	const [more, less] = by < 0 ? [before, after] : [after, before];
	const all: Part[] = [];
	let left = Math.abs(by);
	for (const [key, { count, ref: of, ...look }] of more) {
		const n = of === ref ? Math.min(left, count - (less.get(key)?.count ?? 0)) : 0;
		if (n <= 0) continue;
		left -= n;
		all.push(partOf(pile, { ref: of, count, ...look }, n));
	}
	return left ? [...all, [pile, ref, left]] : all;
}

/** How many of each thing were changed for as many of its kind that are not like it. */
export function swapped(before: ReadonlyMap<string, Some>, after: ReadonlyMap<string, Some>): [ref: string, count: number][] {
	const less = (a: ReadonlyMap<string, Some>, b: ReadonlyMap<string, Some>) => {
		const by = new Map<string, number>();
		for (const [key, { ref, count }] of a) by.set(ref, (by.get(ref) ?? 0) + Math.max(0, count - (b.get(key)?.count ?? 0)));
		return by;
	};
	const more = less(after, before);
	return [...less(before, after)].map(([ref, n]): [string, number] => [ref, Math.min(n, more.get(ref) ?? 0)]).filter(([, n]) => n);
}

/** Which of what came off piles is what went on them, and how many of each, each only once. */
export function met(again: readonly Part[], lain: readonly Part[]): { again: Part; lain: Part; n: number }[] {
	const left = new Map([...again, ...lain].map((part) => [part, part[2]]));
	return again.flatMap((off) =>
		lain.flatMap((on) => {
			const n = Math.min(left.get(off)!, left.get(on)!);
			if (off[0] !== on[0] || off[1] !== on[1] || n <= 0 || !alike(off[3] ?? {}, on[3] ?? {})) return [];
			for (const part of [off, on]) left.set(part, left.get(part)! - n);
			return [{ again: off, lain: on, n }];
		}),
	);
}

/** Puts parts in with others. */
export function joined(to: Part[], from: readonly Part[]): Part[] {
	for (const part of from) {
		const one = to.find(([pile, ref, , look = {}]) => pile === part[0] && ref === part[1] && alike(look, part[3] ?? {}));
		if (one) one[2] += part[2];
		else to.push([...part]);
	}
	return to;
}
