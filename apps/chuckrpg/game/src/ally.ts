import type { Talk } from './keeper';
import { ARROW, BROKEN, Pack, STARTS, SWORD, heals, nameFor, slot, type Ref, type Some } from './pack';
import type { Grid } from './grid';
import type { ItemsKept } from './rows';
import { isWord, words, type Word } from './words';

/** Who comes with the player. */
export const COMPANY = ['ally 0', 'ally 1'];
/** The one the player has woken, who goes ahead. There is never more than one. */
export const THRALL = 'thrall';
/** What an ally picks up of what lies about. */
export const GATHERS: readonly Ref[] = [ARROW, BROKEN, 'coin', 'potion', 'vitality-potion', 'bandage', 'rations'];
/** What heals, the least first. */
const CURES = GATHERS.filter(heals).sort((a, b) => heals(a) - heals(b));
/** How badly one of their limbs has to be hurt for them to do something about it, as a share of it. */
export const HURTS = 0.4;
/** How many ways of healing are offered at once. */
const OFFERS = 2;

/** The bag of one of the player's allies, kept with the player's own things under the ally's name. */
export function bag(kept: ItemsKept, id: string): Pack {
	const pack = (kept.grids[id] ??= { width: 4, height: 3, placed: [] }) as Grid;
	return new Pack({ grids: { pack }, worn: { by_slot: {} } });
}

/** What allies go about in, for now: one in blackened plate, the other in mail. */
export const ARRAYED: Ref[][] = [
	['blackened-barbute', 'blackened-breastplate', 'blackened-greaves', 'blackened-gauntlets', 'blackened-sabatons', 'knights-cape'],
	['chain-coif', 'chain-mail', 'chain-leggings', 'chain-gauntlets', 'chain-boots', 'hooded-cloak'],
];

/** What those who stay with the player are called, by their ids. */
const NAMES: Record<string, Word> = { 'ally 0': 'names.rook', 'ally 1': 'names.bryn' };
export const calledBy = (id: string): string => words(NAMES[id] ?? 'names.ally');

/** Where an ally wears things. */
export const GEAR = [SWORD, 'head', 'chest', 'back', 'hands', 'legs', 'feet'] as const;
export type Gear = (typeof GEAR)[number];

export const place = (id: string, on: Gear): string => `${id}:${on}`;
/** What an ally wears in one place: one thing, kept with the pack in a grid of its own. */
const worn = (kept: ItemsKept, id: string, on: Gear): Pack => new Pack({ grids: { pack: (kept.grids[place(id, on)] ??= { width: 3, height: 3, placed: [] }) as Grid }, worn: { by_slot: {} } });

/** What an ally has on, place by place as `GEAR` has them, put on them the first time they are seen. */
export function arrayed(kept: ItemsKept, id: string): Pack[] {
	const fresh = !kept.grids[place(id, SWORD)];
	const all = GEAR.map((on) => worn(kept, id, on));
	if (!fresh) return all;
	// A save may have all of it in one grid, and in the bag what was worn over that.
	const old = kept.grids[`${id} worn`] as Grid | undefined;
	const had = old?.placed.map(({ item }) => item) ?? ARRAYED[[...id].reduce((n, c) => n + c.charCodeAt(0), 0) % ARRAYED.length].map((ref) => ({ item_ref: ref, count: 1, wear: 0, tier: 0 }));
	const theirs = bag(kept, id);
	GEAR.forEach((on, i) => {
		const item = on === SWORD ? { item_ref: STARTS, count: 1, wear: 0, tier: 0 } : had.find(({ item_ref }) => slot(item_ref) === on);
		if (item) all[i].grid.placed.push({ item, x: 0, y: 0, turned: false });
		const over = old && on !== SWORD && theirs.grid.placed.find((p) => slot(p.item.item_ref) === on);
		if (over) theirs.swap(over, all[i]);
	});
	delete kept.grids[`${id} worn`];
	return all;
}

/** The sword an ally has, if any. */
export const sworded = (kept: ItemsKept, id: string): Ref | null => (arrayed(kept, id)[0].grid.placed[0]?.item.item_ref as Ref | undefined) ?? null;

/** How many cells across and down what a fallen ally has on them is laid out in. */
const LAID = { width: 10, height: 4 };
/** Takes all an ally wears and carries off them, to lie on their body. What there is no room for stays in their bag. */
export function strips(kept: ItemsKept, id: string): Pack {
	const body = new Pack({ grids: { pack: { ...LAID, placed: [] } }, worn: { by_slot: {} } });
	for (const from of [...arrayed(kept, id), bag(kept, id)]) for (const laid of [...from.grid.placed]) from.give(laid, body);
	body.news.length = 0;
	return body;
}

/** All that is in a bag, each kind once. */
export function held({ grid }: Pack): Some[] {
	const all = new Map<Ref, number>();
	for (const { item } of grid.placed) all.set(item.item_ref as Ref, (all.get(item.item_ref as Ref) ?? 0) + item.count);
	return [...all].map(([ref, count]) => ({ ref, count }));
}

export const cures = (pack: Pack): Ref[] => CURES.filter((ref) => pack.count(ref));
/** How much of the harm done to them something heals, 0 to 1. */
export const mends = (ref: Ref): number => Math.min(1, heals(ref) / heals('potion'));

/** Moves all there is room for from one to the other, and returns what that was. */
export function hand(from: Pack, to: Pack): Some[] {
	return held(from).flatMap(({ ref, count }) => {
		const took = count - to.add(ref, count);
		for (let i = 0; i < took; i++) from.take(ref);
		return took ? [{ ref, count: took }] : [];
	});
}

/** So many of something, as it is said. */
export const said = ({ ref, count }: Some): string => {
	const key = `some.${ref}`;
	return isWord(key) ? words(key, { count }) : words('some.thing', { count, item: nameFor(ref).toLowerCase() });
};

export type Answer = { gives: Ref } | 'torch' | 'trade';

/** How an ally is: how badly hurt, 0 to 1, and whether they have a hand free for a torch. */
export interface State {
	hurt: number;
	free: boolean;
	/** Whether they are a dead one that has been woken. */
	woken?: boolean;
	/** What they are called. */
	name?: string;
}

/** What an ally says when spoken to, and what each answer does. */
export function ask({ hurt, free, woken, name = words('names.ally') }: State, theirs: Pack, yours: Pack): { talk: Talk; answers: Answer[] } {
	const has = held(theirs);
	const answers: Answer[] = [];
	const choices: Talk['choices'] = [];
	const offer = (answer: Answer, what: string) => {
		answers.push(answer);
		choices.push([String(answers.length), what]);
	};
	if (hurt > 0) for (const ref of cures(yours).slice(0, OFFERS)) offer({ gives: ref }, words('talk.ally.give', { item: nameFor(ref), count: yours.count(ref) }));
	if (free && yours.count('wall-torch')) offer('torch', words('talk.ally.give_torch'));
	offer('trade', words('talk.ally.trade'));
	const gathered = has.length ? words(woken ? 'talk.thrall.holds' : 'talk.ally.gathered', { list: has.map(said).join(', ') }) : '';
	if (woken) return { talk: { name: words('names.thrall'), line: [hurt >= HURTS ? words('talk.thrall.hurt') : words('talk.thrall.well'), gathered].filter(Boolean).join(' '), choices: [...choices, ['E', words('talk.leave')]] }, answers };
	const line = [
		hurt >= HURTS ? (cures(yours).length ? words('talk.ally.hurt_cure') : words('talk.ally.hurt')) : hurt > 0 ? words('talk.ally.scratches') : words('talk.ally.well'),
		free && yours.count('wall-torch') ? words('talk.ally.torch') : '',
		gathered,
	].filter(Boolean).join(' ');
	return { talk: { name, line, choices: [...choices, ['E', words('talk.leave')]] }, answers };
}
