import { Vector3 } from 'three';
import { GIRTH } from '../foe';
import { Enemy, type Game } from '../game';
import { GOES } from '../haunts';

/** From how far off one who gets no nearer is brought to the player unseen, in metres; how little that is, in metres, and for how long, in seconds. */
const STRAYS = 8;
const STIRS = 0.4;
const WAITS = 4;
const CHEST = 1;

/** Has those who go with the player in the dungeon be beside them again, whom they have lost. */
export function strays(game: Game): (e: number, dt: number) => void {
	const { feet, me } = game;
	const held = new Map<number, { at: Vector3; long: number }>();
	const eye = new Vector3();

	function seen(at: Vector3): boolean {
		const { camera } = game.stage;
		eye.set(at.x, at.y + CHEST, at.z);
		return eye.clone().sub(camera.position).normalize().dot(camera.getWorldDirection(new Vector3())) > 0.4 && !game.warren.footing.struck(camera.position, eye);
	}

	/** Whether one has stood for long where the player does not see them, with nothing to do there. */
	function stuck(e: number, far: number, dt: number): boolean {
		const { at } = Enemy[e];
		const { fray } = game;
		const was = held.get(e);
		if (far < STRAYS || (fray?.mind(e)?.on ?? null) !== null || fray?.leaves.has(e) || !was || was.at.distanceTo(at) > STIRS) {
			if (far < STRAYS) held.delete(e);
			else held.set(e, { at: at.clone(), long: 0 });
			return false;
		}
		was.long += dt;
		return was.long > WAITS && !seen(at);
	}

	return (e, dt) => {
		const { at, level } = Enemy[e];
		const far = Math.hypot(at.x - feet.x, at.z - feet.z);
		if (!stuck(e, far, dt) && far <= GOES) return;
		held.delete(e);
		const back = new Vector3(feet.x, feet.y + 1, feet.z);
		const to = back.clone().add(new Vector3(Math.sin(me.yaw), 0, Math.cos(me.yaw)));
		at.copy(level.struck(back, to) ? back : to);
		at.y = level.ground(at, GIRTH, feet.y);
	};
}
