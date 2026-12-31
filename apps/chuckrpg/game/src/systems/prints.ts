import { query } from 'bitecs';
import { Bulk, In, type Game, type System } from '../game';
import { FEET, prints, type Foot } from '../prints';

/** How far one walks for each foot that comes down, by how wide they are; a horse's four make two lines of prints. */
const STRIDE = 1.6;

/** Presses a print wherever a foot comes down in the valley: the player's, and every walker's that has a body there. */
export function printing(game: Game): System {
	const last = new Map<number, { x: number; z: number; left: boolean }>();
	const step = (key: number, x: number, z: number, r: number, foot: Foot) => {
		const was = last.get(key);
		if (!was) return void last.set(key, { x, z, left: true });
		const [dx, dz] = [x - was.x, z - was.z];
		const gone = Math.hypot(dx, dz);
		// Too far for a step is a leap or a ride, and leaves none.
		if (gone > 3) return void last.set(key, { x, z, left: was.left });
		if (gone < Math.max(0.55, r * STRIDE)) return;
		const yaw = Math.atan2(dx, dz);
		const side = (was.left ? 1 : -1) * FEET[foot].apart;
		prints.press(x + Math.cos(yaw) * side, z - Math.sin(yaw) * side, yaw, foot);
		last.set(key, { x, z, left: !was.left });
	};
	return (dt) => {
		if (!game.rides) step(-1, game.feet.x, game.feet.z, 0.35, 'boot');
		for (const e of query(game.ecs, [Bulk, In])) {
			if (In[e] !== 'valley' || Bulk[e].under) continue;
			const { at, r, long } = Bulk[e];
			step(e, at.x, at.z, r, r >= 0.4 ? 'hoof' : long ? 'paw' : 'boot');
		}
		prints.fill(dt);
	};
}
