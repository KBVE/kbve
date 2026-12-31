import { Object3D, PerspectiveCamera, Scene, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Arm, GRIPPING } from '../arms';
import type { Trade } from '../craft';
import type { Game } from '../game';
import { POSTS, type Post } from '../grindery';
import { Hands } from '../moves';
import { OFF, Pack, SWORD } from '../pack';
import { rig } from '../rig.fixture';
import { Skills } from '../skill';
import { HANDLE, SLANT } from '../sword';
import { BOARDS } from '../tannery';
import { HAMLET, ground, road, woods } from '../valley';
import { EYE } from '../walker';
import { mendery } from './mendery';

const DT = 1 / 60;
const { body } = await rig('character');

function at(post: Post) {
	const own = body();
	const hands = new Hands(new Arm(own, 'l'), new Arm(own, 'r', GRIPPING));
	hands.right.hold(new Object3D(), HANDLE, SLANT);
	const camera = new PerspectiveCamera();
	const pack = new Pack();
	const trades: Trade[] = [];
	const y = ground(post);
	// Before the post, on the side its +z looks to, with x to the right of whoever stands there.
	const on = (x: number, z: number, up = 0) => new Vector3(post.x + Math.cos(post.yaw) * x + Math.sin(post.yaw) * z, y + up, post.z - Math.sin(post.yaw) * x + Math.cos(post.yaw) * z);
	const feet = on(0, 0.85);
	const game = {
		trades, pack, hands, own, later: [], jolt: new Vector3(), skills: new Skills(), shield: { sheathed: true }, stage: { camera, spread: 1 }, feet, me: { yaw: 0, pitch: 0 }, legs: {},
		leans: 0, sink: 0, awake: true, menu: null, life: { dead: null }, rides: false, carries: null, swapping: false, blocking: false,
	} as unknown as Game;
	const run = mendery(game, new Scene());
	const [mine] = trades;
	/** Where on the work the player looks, in metres from its middle: to the right, and away. */
	const looks = { x: 0, y: 0 };
	let now = 0;
	const step = (seconds = DT) => {
		for (let t = 0; t < seconds - 1e-6; t += DT) {
			camera.position.copy(on(0, 0.85 - game.leans, EYE - game.sink));
			camera.lookAt(on(looks.x, -looks.y, post.high));
			camera.updateMatrixWorld(true);
			run(DT, (now += DT));
			hands.update(DT, 0, false);
		}
	};
	const choose = () => {
		mine.asks = true;
		step();
		mine.answers = 1;
		step();
		step(0.8);
	};
	return { mine, pack, game, looks, step, choose };
}

describe('the grindstone and the stake', () => {
	it('stand on level ground, clear of the houses, the road, the trees and the leatherworker', () => {
		for (const p of POSTS) {
			for (const [x, z] of [[-0.4, -0.4], [0.4, 0.4], [1.2, 0]]) expect(Math.abs(ground({ x: p.x + x, z: p.z + z }) - ground(p)), p.at).toBeLessThan(0.12);
			for (const { walls } of HAMLET) for (const w of walls) expect(Math.abs(p.x - w.x) > w.w / 2 + 0.4 || Math.abs(p.z - w.z) > w.d / 2 + 0.4, p.at).toBe(true);
			for (const b of [...BOARDS, ...POSTS.filter((o) => o !== p)]) expect(Math.hypot(b.x - p.x, b.z - p.z)).toBeGreaterThan(1.7);
			expect(Math.abs(p.x - road(p.z))).toBeGreaterThan(1.5);
			expect(woods().every((t) => Math.hypot(t.x - p.x, t.z - p.z) > 2)).toBe(true);
		}
	});

	it('grind a sword keen for whoever treads the stone and draws the blade along it', () => {
		const { mine, pack, looks, step, choose } = at(POSTS[0]);
		const sword = pack.worn.by_slot[SWORD];
		sword.wear = 500;
		pack.add('stone', 1);
		step();
		expect([mine.at, mine.says.length]).toEqual([true, 1]);
		choose();
		expect(mine.out).toBe(true);
		let t = 0;
		for (; mine.gauge && t < 60; t += DT) {
			const { heat, band } = mine.gauge;
			if (heat < band!.low + 0.12) mine.turns = true;
			// To and fro along the edge, a while on each place and off it to cool between.
			looks.x = (((Math.floor(t / 0.3) % 8) + 0.5) / 8 - 0.5) * POSTS[0].wide;
			mine.holds = true;
			step();
		}
		expect(t).toBeLessThan(45);
		expect([sword.wear, pack.count('stone')]).toEqual([0, 0]);
		mine.holds = false;
		step(1.5);
		expect(mine.out).toBe(false);
	});

	it('beat the dents out of a shield for whoever strikes each as hard as it is deep', () => {
		const { mine, pack, looks, step, choose } = at(POSTS[1]);
		pack.worn.by_slot[OFF] = { item_ref: 'iron-shield', count: 1, wear: 100, tier: 0 };
		pack.add('iron-bar', 1);
		choose();
		expect(mine.out).toBe(true);
		const { wide } = POSTS[1];
		for (let n = 0; mine.gauge && n < 400; n++) {
			looks.x = (((n % 20) + 0.5) / 20 - 0.5) * wide;
			looks.y = ((Math.floor(n / 20) + 0.5) / 20 - 0.5) * wide * 0.8;
			mine.holds = false;
			step();
			if (!mine.gauge?.band) continue;
			const want = (mine.gauge.band.low + mine.gauge.band.high) / 2;
			while (mine.gauge && mine.gauge.heat < want) {
				mine.holds = true;
				step();
			}
			mine.holds = false;
			step(0.2);
		}
		expect(mine.gauge).toBeNull();
		expect([pack.worn.by_slot[OFF].wear, pack.count('iron-bar')]).toEqual([0, 0]);
	});

	it('say so when nothing carried is worn', () => {
		const { mine, step } = at(POSTS[0]);
		mine.asks = true;
		step();
		expect(mine.talk!.choices).toHaveLength(1);
	});
});
