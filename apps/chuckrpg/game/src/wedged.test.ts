import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { INN, place } from './folk';
import { furnished, goods } from './household';
import PLANS from './houses.json';
import { HAMLET, floor, footing, founded, type Stand } from './valley';
import { Walker } from './walker';

const MERCHANTS = HAMLET.findIndex((h) => h.house === 'merchants_house_half_timber_a');
for (const i of [INN, MERCHANTS]) {
	const { house } = HAMLET[i];
	founded(i, furnished(JSON.parse(readFileSync(new URL(`./stands/${house}.json`, import.meta.url), 'utf8')) as Stand, goods(PLANS[house] as Parameters<typeof goods>[0])));
}

const own = ({ x, z }: { x: number; z: number }): [u: number, v: number] => {
	const h = HAMLET[INN];
	const [c, n] = [Math.cos(h.yaw), Math.sin(h.yaw)];
	return [(x - h.x) * c - (z - h.z) * n, (x - h.x) * n + (z - h.z) * c];
};
const dice = () => {
	let s = 7;
	return () => (s = (s * 16807) % 2147483647) / 2147483647;
};

/** Nobody goes about for this long and gets no further than that, in seconds and metres. */
const LONG = 40;
const FAR = 1.2;

// As sim/tests/wedged.rs has it of the zone.
it('nobody who leaps about the inn is held there', () => {
	const roll = dice();
	const held: string[] = [];
	for (let k = 0; k < 60; k++) {
		const feet = new Walker(-7.36, 91.24, footing);
		feet.y = 4.2;
		let way = 0;
		let from = { x: 0, y: 0, z: 0 };
		let most = 0;
		for (let t = 0; t < 120 * 60; t++) {
			if (t % 40 === 0) way = roll() * Math.PI * 2;
			if (t % 80 === 10) feet.jump();
			feet.step(1 / 60, Math.sin(way), Math.cos(way));
			if (t === (120 - LONG) * 60) from = { x: feet.x, y: feet.y, z: feet.z };
			if (t > (120 - LONG) * 60) most = Math.max(most, Math.hypot(feet.x - from.x, feet.z - from.z));
		}
		if (most < FAR) held.push(`${k} at ${own(from).map((v) => v.toFixed(2))} up ${(from.y - floor(INN)).toFixed(2)}, went ${most.toFixed(2)} m`);
	}
	expect(held).toEqual([]);
});

it('one between the footings of the merchants\' house, which just hold them, leaps out whichever way they go', () => {
	const from = place(MERCHANTS, -4.56, -15.19);
	for (let way = 0; way < 8; way++) {
		const feet = new Walker(from.x, from.z, footing);
		feet.y = footing.ground(from, 0.3, floor(MERCHANTS) - 1);
		const y = feet.y;
		let high = 0;
		for (let t = 0; t < 240; t++) {
			if (t % 80 === 20) feet.jump();
			feet.step(1 / 60, Math.sin((way * Math.PI) / 4), Math.cos((way * Math.PI) / 4));
			high = Math.max(high, feet.y - y);
		}
		expect(Math.hypot(feet.x - from.x, feet.z - from.z), `way ${way}, ${high} m up`).toBeGreaterThan(1.5);
	}
});

it('nobody is down in the slot at the end of the merchants\' house, and whoever is set down about it gets away whichever way they press', () => {
	const about = Array.from({ length: 21 * 17 }, (_, k) => place(MERCHANTS, -1.5 + (k % 21) / 10, -15.6 + Math.floor(k / 21) / 10)).map((at) => ({ ...at, y: footing.ground(at, 0.3, floor(MERCHANTS) + 0.6) }));
	const stood = about.filter((at) => {
		const to = { x: at.x, z: at.z };
		footing.collide(to, 0.3, at.y);
		return at.y < floor(MERCHANTS) + 1 && Math.hypot(to.x - at.x, to.z - at.z) < 0.02;
	});
	// Where two were found, and where those had been set down.
	const found = [[-18.28, 4.2, 64.41], [-18.3, 4.2, 64.48], [-18.441, 3.85, 64.661], [-17.91, 5.05, 64.76]].map(([x, y, z]) => ({ x, y, z }));
	const slot = [-0.9, -0.8, -0.7, -0.6].map((u) => ({ ...place(MERCHANTS, u, -15.1), y: floor(MERCHANTS) + 0.4 }));
	const held = [...stood, ...found, ...slot].filter(({ x, y, z }) => {
		let far = 0;
		for (let way = 0; way < 8; way++) {
			const feet = new Walker(x, z, footing);
			feet.y = y;
			for (let t = 0; t < 480 && far < 1.2; t++) {
				if (t % 78 === 20) feet.jump();
				feet.step(1 / 60, Math.sin((way * Math.PI) / 4), Math.cos((way * Math.PI) / 4));
				far = Math.max(far, Math.hypot(feet.x - x, feet.z - z));
			}
		}
		return far < 1.2;
	});
	expect(held).toEqual([]);
	expect(stood.filter((at) => slot.some((s) => Math.hypot(s.x - at.x, s.z - at.z) < 0.15))).toEqual([]);
});

it('nobody set down between the two sheets of the wall by its side door, too near each other for a body, is there', () => {
	const between = Array.from({ length: 30 }, (_, k) => place(MERCHANTS, -1.86, 7.4 + k / 10)).filter((at) => {
		const feet = new Walker(at.x, at.z, footing);
		feet.y = floor(MERCHANTS) - 0.1;
		for (let t = 0; t < 60; t++) feet.step(1 / 60, 0, 0);
		return Math.hypot(feet.x - at.x, feet.z - at.z) < 0.2;
	});
	expect(between).toEqual([]);
});

it('one in the notch of the inn\'s end wall, or by it, gets away though what is overhead is too low for a leap', () => {
	const roll = dice();
	for (const [u, v] of [[10.06, 4.65], [9.55, 4.13]])
		for (let k = 0; k < 30; k++) {
			const from = place(INN, u, v);
			const feet = new Walker(from.x, from.z, footing);
			feet.y = footing.ground(from, 0.3, floor(INN));
			let far = 0;
			let way = 0;
			for (let t = 0; t < 60 * 60 && far < 3; t++) {
				if (t % 40 === 0) way = roll() * Math.PI * 2;
				if (t % 80 === 10) feet.jump();
				feet.step(1 / 60, Math.sin(way), Math.cos(way));
				far = Math.max(far, Math.hypot(feet.x - from.x, feet.z - from.z));
			}
			expect(far, `walk ${k} from ${u},${v}, ${feet.y - floor(INN)} up`).toBeGreaterThan(3);
		}
});

it('one shut in between walls that have no top leaps up, but not through them, nor through a ceiling', () => {
	for (const roof of [2.3, 9]) {
		const cell = {
			collide: (at: { x: number; z: number }) => void ([at.x, at.z] = [Math.max(-0.05, Math.min(0.05, at.x)), Math.max(-0.05, Math.min(0.05, at.z))]),
			ground: () => 0,
			struck: () => null,
			roof: () => roof,
		};
		const feet = new Walker(0, 0, cell);
		let high = 0;
		for (let t = 0; t < 600; t++) {
			feet.jump();
			feet.step(1 / 60, Math.sin(t / 50), Math.cos(t / 50));
			high = Math.max(high, feet.y);
			expect(Math.hypot(feet.x, feet.z)).toBeLessThan(0.1);
		}
		expect(high).toBeGreaterThan(roof < 9 ? 0.4 : 2);
		expect(high).toBeLessThan(Math.min(roof - 0.99, 2.6));
	}
});
