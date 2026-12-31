import { Vector3, type Object3D } from 'three';
import { heaped, sprig } from '../eyed';
import { looked, seen, type Game, type System } from '../game';
import { before } from './carry';
import { drawnOf, rite } from './necromancy';
import { spoils } from './spoils';
import { shed, spent } from './sword';
import { lying } from './torch';

/** How far off heaps are looked for, in metres. */
const NEAR = 3;
/** The same for ferns. */
const FERNS = 2.3;

/** Puts a line round what a swing would break, or else round what would be picked up. */
export function mark(game: Game): System {
	const { chambers, feet, life, stage, warren } = game;
	const look = new Vector3();
	const of = (): Object3D[] => {
		if (!game.awake || game.menu || life.dead !== null) return [];
		const off = game.hands.gathers || shed(game) || spent(game).length ? null : spoils(game);
		if (off) return off.meshes;
		const dead = rite(game);
		if (dead) return drawnOf(game, dead.bones);
		const prop = looked(game);
		// A door or a wall is as wide as the way, and needs none.
		if (prop) return prop.kind === 'door' || prop.kind === 'wall' ? [] : chambers.drawn(prop);
		const { camera } = stage;
		const heap = heaped(camera.position, camera.getWorldDirection(look), warren.heaps(feet, NEAR), (at) => seen(game, at));
		if (heap) return chambers.heap(heap.id);
		// A torch on the floor is taken first, and its flame shows it well enough.
		if (lying(game)) return [];
		const piece = game.carries ? null : before(game);
		if (piece) return [...piece.figure.children];
		const fern = sprig(camera.position, look, chambers.ferns.near(feet, FERNS), (at) => seen(game, at));
		return fern ? chambers.ferns.figure(fern) : [];
	};
	return (dt) => stage.outline.show(of(), dt);
}
