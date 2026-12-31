import { Mesh, type Scene } from 'three';
import { tongue } from '../candle';
import { INN } from '../folk';
import type { Game, System } from '../game';
import { glows, homes, roofed } from '../glass';
import { HAMLET, indoors } from '../valley';

/** How near the inn's candles their flames are drawn, and how near it they light the room, in metres. */
const SEEN = 50;
const NEAR = 20;
/** How fast eyes take to its light and to the night again. */
const TAKES = 1.6;

/** The flames of the inn's candles and their light, once its walls are `up`. */
export function candles(game: Game, scene: Scene, up: (at: number) => boolean): System {
	const { all } = game.tapers;
	const { camera } = game.stage;
	const lived = HAMLET.flatMap(({ house }, i) => (homes(house) ? [i] : []));
	const shape = tongue();
	const flames = all.map(({ at }) => {
		const mesh = new Mesh(shape, game.chambers.wrought);
		mesh.position.copy(at);
		scene.add(mesh);
		return mesh;
	});

	return (dt, now) => {
		const far = up(INN) ? camera.position.distanceTo(all[0].at) : Infinity;
		flames.forEach((mesh, i) => {
			mesh.visible = all[i].lit && far < SEEN;
			if (!mesh.visible) return;
			mesh.rotation.set(0.1 * Math.sin(now * 2.3 + i) * Math.sin(now * 5.1 + i), 0, 0.1 * Math.sin(now * 1.9 + i * 2) * Math.sin(now * 6.3));
			mesh.scale.y = 1 + 0.14 * Math.sin(now * 9 + i) * Math.sin(now * 3.7 + i);
		});
		const { x, z } = camera.position;
		const glow = glows(game.hours);
		const to = indoors(INN, x, z) ? game.tapers.much : glow && lived.some((i) => indoors(i, x, z)) ? glow : 0;
		game.homely += (to - game.homely) * (1 - Math.exp(-dt * TAKES));
		roofed(game.homely);
		if (far < NEAR) game.fires.push(...game.tapers.shine(camera.position));
	};
}
