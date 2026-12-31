import type { Vector3 } from 'three';
import { CELL, type Spot, SPAN } from '../dungeon';
import { GIRTH } from '../foe';
import { Enemy, type Game, type System } from '../game';
import { after, floorOf, type Stair } from '../stairs';
import { allied } from './foes';
import { words } from '../words';

/** Moves the player from one level to another, with their company and whatever else is `here`. `behind` says where the rest of the company come out, before they are moved. */
export function bring(game: Game, here: (at: Spot) => boolean, by: Vector3, behind: (n: number) => Spot | null): void {
	const { arrows, brands, drops, dropped, feet, ground, stage } = game;
	// What the zone holds stays where that has it.
	for (const b of brands.all) if (b.body && !b.of?.heap && here(b.glow.at)) brands.shift(b, by);
	for (const a of arrows.list) if (!a.of?.heap && here(a.at)) arrows.shift(a, by);
	for (const { at, of } of drops.items) if (!of?.heap && here(at)) at.add(by);
	for (const { body, mesh } of dropped) {
		if (!here(body.points[0].at)) continue;
		body.shift(by);
		mesh.position.add(by);
	}
	allied(game).filter((e) => !Enemy[e].fallen).forEach((e, n) => {
		const { at } = Enemy[e];
		const to = here(at) ? null : behind(n);
		if (!to) return void at.add(by);
		at.set(to.x + by.x, 0, to.z);
		at.y = ground.ground(at, GIRTH, 0);
	});
	feet.x += by.x;
	feet.y += by.y;
	stage.camera.position.add(by);
	stage.camera.updateMatrixWorld();
}

/** Takes the player from level to level where the stairs turn, with their company and whatever lies on the stairs. */
export function stairs(game: Game): System {
	const { feet, pack } = game;

	function cross(stair: Stair, by: Vector3): void {
		const here = ({ x, z }: Spot) => {
			const s = game.warren.stair(Math.floor(x / CELL), Math.floor(z / CELL));
			return s?.x === stair.x && s.z === stair.z;
		};
		bring(game, here, by, (n) => after(stair, n));
	}

	return () => {
		const over = game.life.dead === null ? game.warren.crossing(feet) : null;
		game.crossed = !!over;
		if (!over) return;
		cross(over.stair, over.by);
		pack.news.push(words(floorOf(Math.floor(feet.x / SPAN)).name));
	};
}
