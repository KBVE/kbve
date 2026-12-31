import { Struck, bodies, targets, type Game, type System } from '../game';

/** Burns all who are on fire where the player is. */
export const burns = (game: Game): System => (dt) => {
	const here = new Set([...bodies(game), ...targets(game)].map((e) => Struck[e]));
	game.burning.update(dt, (of) => here.has(of));
};
