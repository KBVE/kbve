import type { Game } from '../game';
import { ZoneAct, spelldb } from '../rows';
import { WANDS } from '../staves';

/** What someone does beside walking and striking. */
export const ACTS = ZoneAct;

/** Counts what the player does and suffers, for others to see. Asked before each frame. */
export function acts(game: Pick<Game, 'aims' | 'dig' | 'hands' | 'legs' | 'life' | 'rolls' | 'spell'>): () => { act: number; acts: number; hurts: number; spell: number } {
	const { dig, hands, legs, life } = game;
	const all = { act: 0, acts: 0, hurts: 0, spell: 0 };
	const was = { kick: false, cast: null as object | null, reach: false, rolls: null as object | null, health: life.now };
	const did = (act: number) => Object.assign(all, { act, acts: all.acts + 1 });
	return () => {
		const cast = hands.move && hands.move.name !== 'swing' ? hands.move : null;
		const reach = !dig.out && (hands.touch !== null || hands.works !== null);
		if (reach && !was.reach) did(ACTS.reach);
		if (dig.out && dig.strikes) did(ACTS.mine);
		if (cast && cast !== was.cast) {
			did(ACTS.cast);
			all.spell = spelldb[cast.name === 'flick' ? WANDS : game.spell].key;
		} else if (!cast && game.aims.archer.shows > 0) all.spell = 0;
		if (legs.kick && !was.kick) did(ACTS.kick);
		if (game.rolls && game.rolls !== was.rolls) did(ACTS.roll);
		if (life.now < was.health) all.hurts++;
		Object.assign(was, { kick: legs.kick !== null, cast, reach, rolls: game.rolls, health: life.now });
		return all;
	};
}
