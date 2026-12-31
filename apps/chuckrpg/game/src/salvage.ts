import { crafts, ease, learns, list, stows, teaches, wants } from './craft';
import type { Game } from './game';
import { nameFor, sigilOf, type Ref } from './pack';
import type { HeldItem } from './rows';
import { actions, type Action, type Skill } from './skill';
import { entry, type Entry } from './tatters';
import { whole } from './wear';
import { words } from './words';

type Of = Pick<Game, 'pack' | 'skills'>;
export type Salvager = Extract<Skill, 'smithing' | 'leatherworking' | 'tailoring'>;

const apart = (skill: Salvager, how: string): ReadonlyMap<string, Action> => new Map(actions(skill).filter((a) => a.ref.startsWith(how)).map((a) => [a.inputs![0].item_ref, a]));
/** What each profession takes apart, by the thing. */
const TAKES: Record<Salvager, ReadonlyMap<string, Action>> = {
	smithing: apart('smithing', 'melt-'),
	leatherworking: apart('leatherworking', 'unpick-'),
	tailoring: apart('tailoring', 'unpick-'),
};
export const salvages = (skill: Salvager): Action[] => [...TAKES[skill].values()];

/** What of the most there is in it someone gets who has only come to the work; the rest comes with levels. */
const LEAST = 2 / 3;

/** How many of its first output come back at the most: from a thing without wear, by someone the work teaches nothing more. */
export const most = (a: Action): number => a.outputs![0].quantity * (a.outputs![0].chance ?? 1);

/** How many come back of a thing so whole, on average. */
export const share = (a: Action, sound: number, level: number): number => most(a) * sound * (LEAST + (1 - LEAST) * ease(a, level));

/** What comes back of it: part of one is a chance of one, and where there is none there may be scrap. */
export function yields(a: Action, sound: number, level: number, roll: () => number = Math.random): { ref: Ref; count: number }[] {
	const n = share(a, sound, level);
	const count = Math.floor(n) + (roll() < n % 1 ? 1 : 0);
	const [good, poor] = a.outputs!;
	if (count) return [{ ref: good.item_ref as Ref, count }];
	return poor ? [{ ref: poor.item_ref as Ref, count: poor.quantity }] : [];
}

/** What of the player's can be taken apart: only what lies in the pack with no sigil on it, the most worn first. */
export const old = ({ pack }: Pick<Game, 'pack'>, skill: Salvager): HeldItem[] =>
	pack.grid.placed.map((l) => l.item).filter((i) => TAKES[skill].has(i.item_ref) && !sigilOf(i)).sort((a, b) => whole(a) - whole(b));

export const offers = (game: Of, skill: Salvager, begins: (a: Action, item: HeldItem) => void): Entry[] =>
	old(game, skill).map((item) => {
		const a = TAKES[skill].get(item.item_ref)!;
		const level = game.skills.level(skill);
		const sound = whole(item);
		const what = words(skill === 'smithing' ? 'salvage.melt' : 'salvage.unpick', { item: nameFor(item.item_ref), left: Math.round(sound * 100) });
		const one = entry(game, skill, a, what, () => begins(a, item));
		if (level < a.required_level) return one;
		const [n, [good, poor], besides] = [share(a, sound, level), a.outputs!, a.inputs!.slice(1)];
		const costs = besides.length ? words('salvage.with', { what, list: list(besides.map((i) => ({ ref: i.item_ref, count: i.quantity }))) }) : what;
		const says = words('salvage.gives', { what: costs, much: n.toFixed(1), back: nameFor(good.item_ref) });
		return { ...one, says: n < 1 && !poor ? words('salvage.perhaps', { what: says }) : says };
	});

/** Takes a thing apart, for work that is done, or loses it to work that was spoiled. Says what came of it, and returns whether it was there. */
export function salvaged(game: Of, skill: Salvager, a: Action, item: HeldItem, work: { spoiled: boolean; spotless: boolean }): boolean {
	const { pack, skills } = game;
	const laid = pack.grid.placed.find((l) => l.item === item);
	if (!laid || wants(a, (ref) => pack.count(ref)).length) {
		pack.news.push(words('news.smith_short'));
		return false;
	}
	const level = skills.level(skill);
	crafts(a, () => {
		const sound = whole(item);
		pack.scrap(laid);
		for (const { item_ref, quantity } of a.inputs!.slice(1)) for (let k = 0; k < quantity; k++) pack.take(item_ref);
		if (work.spoiled) return;
		const back = yields(a, sound, level);
		stows(pack, back);
		pack.news.push(back.length ? words('salvage.got', { list: list(back) }) : words('salvage.none'));
		learns(game, skill, teaches(a, level, work.spotless));
	});
	return true;
}
