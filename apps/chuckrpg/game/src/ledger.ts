import { catalogue, takes } from './catalogue';
import type { Ref } from './pack';
import { SETS } from './trinkets';
import { STEADS } from './valley';

/** A thing put down in a house: in which thing that holds others, at which of its places, and what. */
export interface Placed {
	into: number;
	slot: number;
	ref: Ref;
}

/** What has changed within the village's houses since they were laid out, by each house's key in `STEADS`: the houses are the same for everyone, so this is all there is to keep or share. */
export interface Diff {
	taken: Record<string, number[]>;
	placed: Record<string, Placed[]>;
}

/** What a player asks to do: take a thing, by its id, or put one down. */
export type Ask = { house: string; take: number } | { house: string; put: Placed };
/** A change made to the diff: one asked for, a thing come back as it was laid out, or the whole of it anew, as on joining or leaving the zone. */
export type Change = Ask | { house: string; back: number } | { reset: Diff };

/** A thing put down's id, from where it is, so every page and the zone name it alike. */
export function putId({ into, slot }: Pick<Placed, 'into' | 'slot'>): number {
	let h = 0x811c9dc5;
	for (const c of `put:${into}#${slot}`) h = Math.imul(h ^ c.charCodeAt(0), 0x01000193);
	return h >>> 0;
}

/** An empty diff. */
export const none = (): Diff => ({ taken: {}, placed: {} });

/** Whether a change may be made to the diff: of a house, thing, place and item this page knows, a thing taken once, and one thing to a place. What the zone sends is held to this as well, as it may be of a newer page or not to be trusted. */
export function allows(diff: Diff, change: Change): boolean {
	if ('reset' in change) return true;
	const stocked = catalogue().get(change.house);
	if (!stocked) return false;
	const placed = diff.placed[change.house] ?? [];
	const taken = diff.taken[change.house] ?? [];
	if ('put' in change) {
		const { into, slot, ref } = change.put;
		return ref in SETS && takes(stocked, into, slot, ref) && !placed.some((p) => p.into === into && p.slot === slot) && !taken.includes(into);
	}
	const id = 'take' in change ? change.take : change.back;
	if (placed.some((p) => putId(p) === id)) return true;
	const thing = stocked.things.get(id);
	if (!thing) return false;
	return 'take' in change ? !!thing.ref && !taken.includes(id) : taken.includes(id);
}

/** Makes a change the diff allows. A thing put down and taken again, or come back, leaves nothing behind. */
export function apply(diff: Diff, change: Change): void {
	if ('reset' in change) {
		diff.taken = structuredClone(change.reset.taken);
		diff.placed = structuredClone(change.reset.placed);
		return;
	}
	const key = change.house;
	if ('put' in change) {
		(diff.placed[key] ??= []).push({ ...change.put });
		return;
	}
	const id = 'take' in change ? change.take : change.back;
	const placed = diff.placed[key] ?? [];
	const at = placed.findIndex((p) => putId(p) === id);
	if (at >= 0) {
		placed.splice(at, 1);
		if (!placed.length) delete diff.placed[key];
	} else if ('take' in change) (diff.taken[key] ??= []).push(id);
	else {
		diff.taken[key] = (diff.taken[key] ?? []).filter((t) => t !== id);
		if (!diff.taken[key].length) delete diff.taken[key];
	}
}

/** Who says whether a change is made: the save, for one player alone, or the zone everyone shares. Asking is answered later, by the number it gave; `Asked` sees to what never is, as when the line is lost. */
export interface Ledger {
	readonly diff: Diff;
	ask(ask: Ask): number;
	/** The answers to what was asked since last looked, each once. */
	answers(): { no: number; made: boolean }[];
	/** Changes made since last looked, the player's own and others', in the order made. */
	heard(): Change[];
}

/** The ledger of one player alone, over the save's diff: every change the diff allows is made at once. */
export function local(diff: Diff): Ledger {
	const news: Change[] = [];
	const told: { no: number; made: boolean }[] = [];
	let next = 1;
	return {
		diff,
		ask(ask) {
			const no = next++;
			const made = allows(diff, ask);
			if (made) {
				apply(diff, ask);
				news.push(ask);
			}
			told.push({ no, made });
			return no;
		},
		answers: () => told.splice(0),
		heard: () => news.splice(0),
	};
}

/** The save's diff, with an older save's houses known by their place in `HAMLET`, and what it put down before places were fixed left out. */
export function kept(save: { taken?: Record<string, number[]>; placed?: Record<string, unknown[]> } | null | undefined): Diff {
	const diff = none();
	const named = (key: string) => (/^\d+$/.test(key) ? STEADS[Number(key)] : key);
	for (const [key, ids] of Object.entries(save?.taken ?? {})) if (named(key)) diff.taken[named(key)!] = [...ids];
	for (const [key, all] of Object.entries(save?.placed ?? {})) {
		const fit = all.filter((p): p is Placed => typeof p === 'object' && p !== null && 'into' in p && 'slot' in p && 'ref' in p);
		if (named(key) && fit.length) diff.placed[named(key)!] = fit.map((p) => ({ ...p }));
	}
	return diff;
}
