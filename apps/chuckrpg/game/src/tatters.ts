import { crafts, learns, list, paged, spends, teaches, turned, wants, along } from './craft';
import type { Game } from './game';
import type { Talk } from './keeper';
import { mended, mending, mendOf, worth, type Mend } from './mending';
import { nameFor, type Ref } from './pack';
import { professiondb, type HeldItem } from './rows';
import type { Action, Skill } from './skill';
import { whole } from './wear';
import { gloss, words } from './words';

/** One line of a list of what can be done at a place: what it says, and what choosing it does, which returns why not if it cannot be. */
export interface Entry {
	says: string;
	does(): string | void;
}
type Of = Pick<Game, 'pack' | 'skills'>;

/** What a row of a profession would make, to be begun by `begins`. */
export function entry({ pack, skills }: Of, skill: Skill, a: Action, what: string, begins: () => void): Entry {
	const level = skills.level(skill);
	const name = gloss(professiondb[skill].name);
	return {
		says: level < a.required_level ? words('talk.craft.low', { what, skill: name, level: a.required_level }) : words('talk.smith.takes', { what, list: list((a.inputs ?? []).map((i) => ({ ref: i.item_ref, count: i.quantity }))) }),
		does: () => {
			if (skills.level(skill) < a.required_level) return words('talk.craft.too_low', { skill: name, level: a.required_level });
			const short = wants(a, (ref) => pack.count(ref));
			if (short.length) return words('talk.smith.short', { list: list(short) });
			begins();
		},
	};
}

/** All of the player's that is worn and is made good in one of these ways, the worst first. */
export const tattered = ({ pack }: Pick<Game, 'pack'>, hows: readonly Mend[]): HeldItem[] =>
	[...Object.values(pack.worn.by_slot), ...pack.grid.placed.map((l) => l.item)].filter((i) => i && hows.includes(mendOf(i.item_ref)!) && worth(i.item_ref as Ref, i.wear)).sort((a, b) => whole(a) - whole(b));

export const mends = (game: Of, hows: readonly Mend[], begins: (a: Action, item: HeldItem, how: Mend) => void): Entry[] =>
	tattered(game, hows).map((item) => {
		const how = mendOf(item.item_ref)!;
		const a = mending(how);
		return entry(game, SKILLED[how], a, words('mend.what', { item: nameFor(item.item_ref), left: Math.round(whole(item) * 100) }), () => begins(a, item, how));
	});
const SKILLED: Record<Mend, Skill> = { whet: 'smithing', planish: 'smithing', sew: 'leatherworking', darn: 'tailoring', dress: 'carpentry' };

/** Makes a thing good that is still the player's, for work that is done, or takes what spoiled work was done with. Says how it went. */
export function fixes(game: Of, a: Action, how: Mend, item: HeldItem, work: { flaws: number; spoiled: boolean; spotless: boolean }): void {
	const { pack, skills } = game;
	const has = Object.values(pack.worn.by_slot).includes(item) || pack.grid.placed.some((l) => l.item === item);
	if (!has || !spends(pack, a)) return void pack.news.push(words('news.smith_short'));
	const name = nameFor(item.item_ref);
	if (work.spoiled) return void pack.news.push(words('mend.fails', { item: name }));
	item.wear = mended(item.wear, work.flaws);
	pack.news.push(words(work.spotless ? 'mend.new' : 'mend.done', { item: name }));
	crafts(a, () => learns(game, SKILLED[how], teaches(a, skills.level(SKILLED[how]), work.spotless)));
}

/** A list of entries that is turned over a page at a time, and closed by whatever is chosen from it. */
export class Menu {
	private page = 0;
	constructor(
		private readonly game: Game,
		private readonly skill: Skill,
		private readonly name: string,
		private readonly line: string,
		private readonly of: () => Entry[],
	) {}

	talk(line?: string): Talk {
		const { skills } = this.game;
		const level = skills.level(this.skill);
		const all = this.of();
		return {
			name: `${this.name} (${gloss(professiondb[this.skill].name)} ${level}, ${along(skills, this.skill, level)}%)`,
			line: line ?? this.line,
			choices: [...paged(all, this.page).map(({ says }, k): [string, string] => [String(k + 1), says]), ...(all.length > 9 ? [['9', words('talk.smith.more')] as [string, string]] : []), ['E', words('talk.leave')]],
		};
	}

	/** Chooses the line at a key, from 1. Returns what is to be shown now, or null once something was begun. */
	choose(key: number): Talk | null {
		const all = this.of();
		if (key === 9 && all.length > 9) {
			this.page = turned(all, this.page);
			return this.talk();
		}
		const at = paged(all, this.page)[key - 1];
		if (!at) return this.talk();
		const no = at.does();
		return no ? this.talk(no) : null;
	}
}
