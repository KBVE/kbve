import { Enemy, bodies, type Game, type System } from '../game';

/** Builds the dungeon round the player and moves what of it moves. */
export function dungeon(game: Game): System {
	const { bones, chambers, feet, gore, shards, soot, stains, warren, wreck } = game;
	warren.gone = ({ lo, hi }) => {
		stains.clear(lo, hi);
		soot.clear(lo, hi);
		gore.stir(lo, hi);
		wreck.stir();
		bones.stir();
		for (const heap of game.thrown) heap.stir();
		for (const e of bodies(game)) Enemy[e].fallen?.wake();
	};
	return (dt) => {
		chambers.update(feet, 1, warren.ready(feet));
		chambers.swing(dt);
		shards.update(dt);
		wreck.update(dt);
		bones.update(dt);
	};
}
