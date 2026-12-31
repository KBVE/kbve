import type { Game } from './game';
import { words, type Word } from './words';

/** What the zone calls what grows wild, before the name it has in `foraging`, and of that the bushes of the woods, before their spot. */
export const PICK = 'pick ';
export const BUSH = `${PICK}b`;

/** A vein of ore out in the valley, before where it is, and a dead wolf, before its number. */
export const VEIN = 'vein ';
export const WOLF = 'wolf ';
/** And what a thing in the dungeon holds, before the thing's id. */
export const LOOT = 'loot ';

/** What became of a claim: it is the player's, another had it first, or nobody could be asked. */
export type Claimed = 'made' | 'taken' | 'apart';

/** Who says whose something is that all share and only one may have. */
export interface Arbiter {
	claim(id: string, done: (how: Claimed) => void): void;
}

/** Has the zone say whether something is the player's, who has it once that is said and not before. Alone all is theirs; cut off from the zone nothing is, or another could have it too. */
export function claim(game: Pick<Game, 'arbiter' | 'apart' | 'pack'>, id: string, done: (made: boolean) => void, taken: Word = 'news.forage_taken'): void {
	const ends = (how: Claimed) => {
		if (how !== 'made') game.pack.news.push(words(how === 'taken' ? taken : 'online.apart'));
		done(how === 'made');
	};
	if (game.arbiter) game.arbiter.claim(id, ends);
	else ends(game.apart ? 'apart' : 'made');
}
