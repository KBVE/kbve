import { readFileSync } from 'node:fs';
import { AnimationClip, Vector3 } from 'three';
import { expect, it } from 'vitest';
import { Foe, GIRTH } from './foe';
import { INN, place } from './folk';
import { furnished, goods } from './household';
import PLANS from './houses.json';
import { body as figure } from './skeleton.fixture';
import { HAMLET, floor, footing, founded, type Stand } from './valley';
import { onward } from './systems/trail';
import { Walker, beside, creep } from './walker';

founded(INN, furnished(JSON.parse(readFileSync(new URL('./stands/inn.json', import.meta.url), 'utf8')) as Stand, goods(PLANS.inn as Parameters<typeof goods>[0])));

const own = ({ x, z }: { x: number; z: number }): [u: number, v: number] => {
	const h = HAMLET[INN];
	const [c, n] = [Math.cos(h.yaw), Math.sin(h.yaw)];
	return [(x - h.x) * c - (z - h.z) * n, (x - h.x) * n + (z - h.z) * c];
};
const dice = () => {
	let s = 7;
	return () => (s = (s * 16807) % 2147483647) / 2147483647;
};

it('nobody who jumps about the inn goes through its ceiling', () => {
	const roll = dice();
	const starts = [[-1.5, 2], [6, 0], [0.5, 1.8], [3, 3]];
	for (let k = 0; k < 200; k++) {
		const at = place(INN, starts[k % 4][0], starts[k % 4][1]);
		const feet = new Walker(at.x, at.z, footing);
		feet.y = floor(INN) + 0.02;
		let way = roll() * 7;
		for (let t = 0; t < 900; t++) {
			if (roll() < 0.02) way = roll() * 7;
			if (roll() < 0.04) feet.jump();
			const was = feet.y;
			feet.step(1 / 60, Math.sin(way), Math.cos(way));
			expect(feet.y - was, `walk ${k} at ${own(feet)}, ${was - floor(INN)}`).toBeLessThan(0.55);
		}
	}
});

it('whoever is put beside one who stands before the bar is not behind it', () => {
	const y = floor(INN);
	for (let u = -3.5; u < 1.5; u += 0.25)
		for (const v of [1.4, 1.8, 2.1])
			for (let a = 0; a < 16; a++)
				for (const right of [true, false]) {
					const at = place(INN, u, v);
					footing.collide(at, 0.3, y);
					expect(own(beside(footing, { ...at, y }, (a * Math.PI) / 8, right))[1], `${u},${v},${a}`).toBeLessThan(2.7);
				}
});

it('an ally is neither walked nor shoved through the bar, however slow the frames are', () => {
	const y = floor(INN);
	for (const fps of [10, 30, 120])
		for (let u = -4.4; u < 1.4; u += 0.2)
			for (const way of [-0.5, 0, 0.5]) {
				const [from, to] = [place(INN, u, 1.2), place(INN, u + way, 2.2)];
				const foe = new Foe(figure(), new AnimationClip('idle', 1, []));
				foe.level = footing;
				foe.at.set(from.x, y, from.z);
				footing.collide(foe.at, GIRTH, y);
				foe.update(0, new Vector3());
				const go = new Vector3(to.x - from.x, 0, to.z - from.z).normalize();
				for (let t = 0; t < 3 * fps; t++) {
					foe.walk(go, 4);
					// As one the player walks into is, every other time.
					if (t % 2) foe.at.addScaledVector(go, 0.5);
					foe.update(1 / fps, new Vector3());
					const [au, av] = own(foe.at);
					if (au > 1.6) break;
					expect(av, `${fps} a second, from ${u.toFixed(1)} by ${way}: ${au.toFixed(2)}`).toBeLessThan(2.75);
				}
			}
});

it('one who is shut within something walks out of it', () => {
	const door = { collide: (at: { x: number; z: number }) => void (Math.abs(at.x) < 0.5 && (at.x = at.x < 0 ? -0.5 : 0.5)) };
	for (const x of [-0.3, 0, 0.4])
		for (const way of [-1, 1]) {
			const at = { x, z: 0 };
			for (let i = 0; i < 60; i++) creep(door, at, GIRTH, 0, 0.03 * way, 0);
			expect(Math.abs(at.x)).toBeGreaterThanOrEqual(0.5);
		}
	// But one who comes at it from outside is not put through it.
	const at = { x: -0.6, z: 0 };
	for (let i = 0; i < 60; i++) creep(door, at, GIRTH, 0, 0.9, 0);
	expect(at.x).toBeLessThanOrEqual(-0.5);
});

it('an ally follows up the stair and down it by where the player went', () => {
	const y = floor(INN);
	// Up from the room, as the random walks found it.
	const plan = [[5.8, 4.8], [7.9, 4.9], [8.8, 4.9], [8.8, 3], [6, 3]];
	const been: { x: number; y: number; z: number }[] = [];
	const lead = { ...place(INN, plan[0][0], plan[0][1]), y };
	for (const [u, v] of plan.slice(1)) {
		const to = place(INN, u, v);
		for (let t = 0; t < 400 && Math.hypot(to.x - lead.x, to.z - lead.z) > 0.1; t++) {
			const far = Math.hypot(to.x - lead.x, to.z - lead.z);
			creep(footing, lead, 0.3, lead.y, ((to.x - lead.x) / far) * 0.05, ((to.z - lead.z) / far) * 0.05);
			lead.y = footing.ground(lead, 0.3, lead.y);
			const last = been.at(-1);
			if (!last || Math.hypot(last.x - lead.x, last.z - lead.z) > 0.6) been.push({ ...lead });
		}
	}
	expect(lead.y - y, `${own(lead)}`).toBeGreaterThan(3);
	for (const way of [been, [...been].reverse()]) {
		const at = { ...way[0] };
		const end = way.at(-1)!;
		for (let t = 0; t < 900; t++) {
			const to = onward(way, at, 1);
			if (!to) break;
			const far = Math.hypot(to.x - at.x, to.z - at.z) || 1;
			creep(footing, at, GIRTH, at.y, ((to.x - at.x) / far) * 0.05, ((to.z - at.z) / far) * 0.05);
			at.y = Math.max(footing.ground(at, GIRTH, at.y), at.y - 0.05);
		}
		expect(Math.abs(at.y - end.y), `ended at ${own(at)}, ${at.y - y}`).toBeLessThan(0.5);
	}
});
