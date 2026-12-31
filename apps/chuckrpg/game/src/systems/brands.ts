import { Vector3, type BufferGeometry, type Mesh } from 'three';
import type { Brand } from '../brands';
import { GIRTH, TALL } from '../foe';
import { Enemy, Side, Struck, bodies, targets, type Game, type System } from '../game';
import { COSTS } from '../guard';
import { harm } from '../harm';
import { touched } from '../limbs';
import { temper } from '../hilt';
import { chip } from '../strike';
import { glow, type Look } from './sword';
import { ward } from './guard';
import { dents } from './wear';

/** Slower than this a thrown one does nothing, in metres a second. */
const SLOW = 3;
/** What one takes of the limb it meets, how many sword blows of push it has, and how long it sets someone alight, in seconds. */
const HARM = 0.6;
const FORCE = 0.8;
export const ALIGHT = 3;
/** What one thrown at the player does of its thrower's blow, and what the burn after it does, and when. */
const THROWN = 0.6;
const SCORCH = 3;
export const SCORCHES = 0.6;
const JOLT = 0.07;
const R = 0.06;
/** Further off than this none is drawn, in metres. */
const SEEN = 32;
/** How often one looks again for what it lies on, in seconds. */
const WAKES = 2;

/** Moves the torches that are nobody's, burns whom they hit, and burns on. */
export function brands(game: Game): System {
	const { brands, burning, feet, life, me, pack } = game;
	let wakes = 0;

	function meet(brand: Brand, dt: number): void {
		const { body, by, last, met } = brand;
		const { at } = body!.points[0];
		const way = at.clone().sub(last);
		if (way.length() / dt < SLOW) return;
		const back = way.clone().multiplyScalar(-0.75 / dt);
		way.normalize();
		const thrower = by === null ? 'ally' : Side[by];
		const at_ = thrower === 'ally' ? targets(game) : bodies(game).filter((e) => Side[e] === 'ally');
		for (const e of at_) {
			const hit = Struck[e];
			const on = met.has(e) ? null : touched(last, at, R, hit.limbs);
			if (!on) continue;
			met.add(e);
			hit.hit(way, FORCE, on.at, by);
			if (on.limb.health > 0) hit.cut(on.limb, HARM, way);
			if (!hit.bleeds) chip(game, hit, on.at, way, 0.5);
			burning.kindle(hit, on.limb, ALIGHT, { a: on.at, b: on.at, from: way });
			return body!.push(back);
		}
		if (thrower === 'ally' || met.has('player') || life.slips || life.dead !== null) return;
		const p = new Vector3();
		for (let k = 0; k <= 8; k++) {
			p.lerpVectors(last, at, k / 8);
			if (Math.hypot(p.x - feet.x, p.z - feet.z) > GIRTH + R || p.y < feet.y || p.y > feet.y + TALL) continue;
			met.add('player');
			const warded = ward(game, way, COSTS.thrown);
			if (warded !== 'breaks') game.jolt.x = warded ? JOLT / 2 : JOLT;
			if (!warded && life.hurt(pack.soften(harm(Enemy[by!]) * THROWN))) {
				game.scorch = SCORCHES;
				dents(game);
			}
			return body!.push(back);
		}
	}

	return (dt) => {
		brands.update(dt);
		for (const e of bodies(game)) {
			const { heat, heating, sword } = Enemy[e];
			temper(heat, dt, heating);
			if (sword) glow((sword.mesh as Mesh<BufferGeometry, Look>).material, heat);
		}
		wakes += dt;
		for (const b of brands.all) {
			if (b.body && dt) meet(b, dt);
			if (wakes > WAKES) b.body?.wake();
			if (b.body) b.item.mesh.visible = Math.hypot(b.glow.at.x - feet.x, b.glow.at.z - feet.z) < SEEN;
			game.fires.push(b.glow);
		}
		if (wakes > WAKES) wakes = 0;
		if (game.scorch === null || !dt) return;
		game.scorch -= dt;
		if (game.scorch > 0) return;
		game.scorch = null;
		if (life.hurt(SCORCH)) game.jolt.x = JOLT / 2;
	};
}
