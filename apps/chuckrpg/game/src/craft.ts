import type { Game } from './game';
import type { Talk } from './keeper';
import { nameFor, type Pack, type Ref } from './pack';
import { itemdb, professiondb } from './rows';
import { actions, needs, type Action, type Skill } from './skill';
import { tally } from './tally';
import { gloss, words } from './words';

const made = (a: Action) => [...(a.inputs ?? []), ...(a.outputs ?? [])].every(({ item_ref }) => item_ref in itemdb);
/** What of a profession can be made at a place, of what the game has all of the items for, the easiest first. */
export const recipes = (skill: Skill, at: string): Action[] => actions(skill).filter((a) => a.outputs && a.facility_refs?.includes(at) && made(a)).sort((a, b) => a.required_level - b.required_level);

/** What is still wanting for one, of what `count` says there is. */
export const wants = (a: Action, count: (ref: Ref) => number): { ref: Ref; count: number }[] => (a.inputs ?? []).map(({ item_ref, quantity }) => ({ ref: item_ref as Ref, count: quantity - count(item_ref as Ref) })).filter((w) => w.count > 0);

/** How far over what it asks someone at `level` is, 0 to 1 where it teaches them nothing more. */
export const ease = (a: Action, level: number): number => Math.max(0, Math.min(1, (level - a.required_level) / Math.max(1, (a.outgrown_level ?? a.required_level + 20) - a.required_level)));

/** What comes of finished work: what its row gives, each by its chance, and one more of the first by the chance that being over its level gives. */
export function gives(a: Action, level: number, roll: () => number): { ref: Ref; count: number }[] {
	const spare = roll() < (a.spare_per_level ?? 0) * Math.max(0, level - a.required_level) ? 1 : 0;
	return (a.outputs ?? []).flatMap((o, k) => (o.chance !== undefined && roll() >= o.chance ? [] : [{ ref: o.item_ref as Ref, count: o.quantity + (k ? 0 : spare) }]));
}

/** What it teaches: twice as much for work without a flaw, and nothing to one who has outgrown it. */
export const teaches = (a: Action, level: number, spotless: boolean): number => (level >= (a.outgrown_level ?? Infinity) ? 0 : a.xp_reward * (spotless ? 2 : 1));

/** Does what belongs to an action's work, so that the zone knows it for that. One that takes nothing is only found. */
export const crafts = <T>(a: Action, does: () => T): T => (a.inputs?.length ? tally.deed('made', a.ref, does) : does());

/** Takes what it is made of, unless some of that is wanting. */
export function spends(pack: Pack, a: Action): boolean {
	if (wants(a, (ref) => pack.count(ref)).length) return false;
	crafts(a, () => {
		for (const { item_ref, quantity } of a.inputs ?? []) for (let k = 0; k < quantity; k++) pack.take(item_ref);
	});
	return true;
}

/** Puts what was made or found in the pack; what there is no room for falls at their feet. */
export function stows(pack: Pack, all: readonly { ref: Ref; count: number }[]): void {
	for (const { ref, count } of all) {
		const over = pack.add(ref, count);
		if (over) pack.thrown.push({ ref, count: over });
	}
}

/** Teaches so much of a profession, and says so if a level is come to. */
export function learns({ pack, skills }: Pick<Game, 'pack' | 'skills'>, skill: Skill, much: number): void {
	const rose = skills.gain(skill, much);
	if (rose !== null) pack.news.push(words('news.skill_rose', { skill: gloss(professiondb[skill].name), level: rose }));
}

/** Finished work: gives what its row does and teaches it. What it is made of is to be spent first. */
export function pays(game: Pick<Game, 'pack' | 'skills'>, skill: Skill, a: Action, spotless: boolean, roll: () => number = Math.random): void {
	const level = game.skills.level(skill);
	crafts(a, () => {
		stows(game.pack, gives(a, level, roll));
		learns(game, skill, teaches(a, level, spotless));
	});
}

/** How far to the next level, 0 to 100. */
export function along({ xp }: Game['skills'], skill: Skill, level: number): number {
	const [low, high] = [needs(skill, level), needs(skill, level + 1)];
	return Math.floor((100 * ((xp[skill] ?? 0) - low)) / Math.max(1, high - low));
}

/** So many of each, to be read. */
export const list = (all: readonly { ref: string; count: number }[]): string => all.map(({ ref, count }) => words('prompts.smith_part', { count, item: nameFor(ref) })).join(', ');

/** What is seen of work as it goes: where it is, 0 to 1, the band it is to be kept in or null for work that is judged by eye, how far it is done, its flaws, and the shades under, in and over the band. */
export interface Gauge {
	heat: number;
	band: { low: number; high: number } | null;
	done: number;
	flaws: number;
	shades?: readonly [string, string, string];
	/** Whether it goes under the work, which fills the middle of the view. */
	low?: boolean;
}

/** What a player works at with their hands. Its own system keeps it; the keys, the mouse and the view go through it. */
export interface Trade {
	/** Whether E would begin it here, and whether it is being worked: then every key below is its own. */
	at: boolean;
	out: boolean;
	/** The choice of what to make, if that is asked. */
	talk: Talk | null;
	/** What each key does. */
	says: [key: string, what: string][];
	gauge: Gauge | null;
	/** Set by the keys for a frame: E, a digit, a click and R; and for as long as it is held, the mouse. */
	asks: boolean;
	answers: number | null;
	strikes: boolean;
	turns: boolean;
	holds: boolean;
}

/** A trade to be worked; its system puts it in `game.trades` as it is made. */
export const trade = (): Trade => ({ at: false, out: false, talk: null, says: [], gauge: null, asks: false, answers: null, strikes: false, turns: false, holds: false });

/** What the keys asked since the last frame, which is asked only once. */
export function asked(t: Trade): Pick<Trade, 'asks' | 'answers' | 'strikes' | 'turns' | 'holds'> {
	const { asks, answers, strikes, turns, holds } = t;
	Object.assign(t, { asks: false, answers: null, strikes: false, turns: false });
	return { asks, answers, strikes, turns, holds };
}

/** Whether the player is up and about, and whether their hands are free besides. One of these is to hold for opening, staying open and choosing alike. */
export const calm = (game: Game): boolean => game.awake && !game.menu && game.life.dead === null && !game.rides && !game.carries && !game.rolls;
export const free = (game: Game): boolean => {
	const { hands } = game;
	return calm(game) && !hands.touch && !hands.holding && !hands.gathers && !hands.works && !hands.move && !game.swapping;
};

/** So much of a long list as leaves a key to turn it over. */
export const paged = <T>(all: readonly T[], page: number): readonly T[] => (all.length > 9 ? all.slice(page * 8, page * 8 + 8) : all);
export const turned = (all: readonly unknown[], page: number): number => (page + 1) % Math.ceil(all.length / 8);

/** The choice of what to make at a place, for `Trade.talk`. */
export function choices(game: Pick<Game, 'pack' | 'skills'>, skill: Skill, all: readonly Action[], name: string, line: string): Talk {
	const level = game.skills.level(skill);
	return {
		name: `${name} (${gloss(professiondb[skill].name)} ${level}, ${along(game.skills, skill, level)}%)`,
		line,
		choices: [
			...all.slice(0, 9).map((a, k): [string, string] => {
				const what = a.outputs?.length ? nameFor(a.outputs[0].item_ref) : gloss(a.name);
				return [String(k + 1), level < a.required_level ? words('talk.craft.low', { what, skill: gloss(professiondb[skill].name), level: a.required_level }) : words('talk.smith.takes', { what, list: list((a.inputs ?? []).map((i) => ({ ref: i.item_ref, count: i.quantity }))) })];
			}),
			['E', words('talk.leave')],
		],
	};
}
