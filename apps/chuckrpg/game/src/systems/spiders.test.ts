import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { BLOCK, CELL, SPAN, dice } from '../dungeon';
import { wild } from '../cavern';
import { faces } from '../masonry.fixture';
import { rig } from '../rig.fixture';
import { Spider } from '../spider';
import { Warren } from '../warren';
import { AROUND } from '../modules';
import { HIGH } from '../room';
import { APART } from '../stairs';
import { ground, hung } from './spiders';

const cell = (v: number) => Math.floor(v / CELL);
const model = await rig('spider');

describe('spiders in a dungeon', () => {
	it.each([3, 7, 21])('get to someone round corners without going through a wall, in dungeon %i', (seed) => {
		const w = new Warren(seed);
		while (w.scout(w.start));
		const land = ground(w);
		const d = dice(seed);
		const random = () => d(4096) / 4096;
		let [tried, came] = [0, 0];
		for (let i = 0; i < 4000 && tried < 10; i++) {
			const [x, z] = [w.start.x + (random() - 0.5) * 16, w.start.z + (random() - 0.5) * 16];
			if (!w.open(cell(x), cell(z)) || !land.dry(x, z, land.ground(x, z))) continue;
			const prey = new Vector3(w.start.x, 0, w.start.z);
			const at = new Vector3(x, land.ground(x, z), z);
			if (at.distanceTo(prey) < 3 || !land.dry(prey.x, prey.z, 0) || !land.toward(at, prey)) continue;
			tried++;
			const figure = model.body();
			figure.position.copy(at);
			// It is told of them all the way, or it would give up.
			const s = new Spider(figure, model.clips, { ...land, sees: () => true }, null, random);
			let bitten = false;
			for (let t = 0; t < 25 && !bitten; t += 1 / 30) {
				bitten = !!s.update(1 / 30, prey) || s.does === 'bite';
				expect(w.open(cell(s.at.x), cell(s.at.z))).toBe(true);
				if (!s.hunting) s.hit(new Vector3());
			}
			came += +bitten;
		}
		expect(tried).toBeGreaterThan(4);
		expect(came / tried).toBeGreaterThanOrEqual(0.8);
	});

	it.each([3, 7, 21])('hang right under the ceiling as it is drawn, where whoever stands by sees them, in dungeon %i', (seed) => {
		const w = new Warren(seed);
		const [land, { over, between }, d] = [ground(w), faces(w), dice(seed)];
		const random = () => d(1 << 20) / (1 << 20);
		let [all, sags, looks] = [0, 0, 0];
		for (let i = 0; i < 6000; i++) {
			const [x, z] = [(random() * 6 - 3) * SPAN, (random() * 6 - 3) * SPAN];
			if (wild(cell(x), 0) || !w.open(cell(x), cell(z))) continue;
			const y = land.ground(x, z);
			const roof = land.dry(x, z, y) ? hung(w, { x, y, z }) : null;
			if (roof === null) continue;
			all++;
			sags += +(w.footing.roof!({ x, z }) - roof > 0.2);
			// Where a corner is broken off, the rounding under it comes out a hair further.
			expect(roof - over({ x, z })[0], `${x}, ${z}`).toBeLessThan(0.02);
			expect(over({ x, z })[0] - roof, `${x}, ${z}`).toBeLessThan(1e-4);
			const middle = new Vector3(x, roof - 0.13, z);
			for (const [dx, dz] of [[3.5, 0], [-3.5, 0], [0, 3.5], [0, -3.5]]) {
				const eye = new Vector3(x + dx, y + 1.62, z + dz);
				if (!w.open(cell(eye.x), cell(eye.z)) || w.footing.struck(eye, middle)) continue;
				looks++;
				expect(between(eye, middle), `${x}, ${z} from ${eye.x}, ${eye.z}`).toBe(false);
			}
		}
		expect(all).toBeGreaterThan(500);
		expect(sags).toBeGreaterThan(20);
		expect(looks).toBeGreaterThan(500);
	});

	it('hang in a cave as high as its rock is', () => {
		const w = new Warren(7);
		const bx = [...Array(4000).keys()].find((bx) => wild(bx * BLOCK, 0))!;
		const d = dice(7);
		let all = 0;
		for (let i = 0; i < 4000; i++) {
			const [x, z] = [(bx + d(4096) / 4096) * SPAN, (d(4096) / 1024 - 2) * SPAN];
			if (!w.open(cell(x), cell(z)) || w.stair(cell(x), cell(z)) || w.lift(cell(x), cell(z))) continue;
			const y = w.footing.ground({ x, z }, 0, 0);
			const roof = w.footing.roof!({ x, z });
			expect(w.ceiling({ x, z })).toBe(roof);
			expect(hung(w, { x, y, z })).toBe(roof - y < HIGH + 0.3 ? roof : null);
			all++;
		}
		expect(all).toBeGreaterThan(100);
	});

	it('bite nobody through the bars of a gate', () => {
		const w = new Warren(3);
		while (w.scout(w.start));
		const land = ground(w);
		const clear = (x: number, z: number) => w.open(x, z) && !w.stair(x, z) && !w.props({ x: (x + 0.5) * CELL, z: (z + 0.5) * CELL }, CELL).length;
		const n = [...Array(400).keys()].find((n) => [-1, 0, 1].every((d) => clear(cell(w.start.x) + (n % 20) - 10, cell(w.start.z) + Math.floor(n / 20) - 10 + d)))!;
		const on = { x: (cell(w.start.x) + (n % 20) - 9.5) * CELL, z: (cell(w.start.z) + Math.floor(n / 20) - 9.5) * CELL };
		const bites = () => {
			const figure = model.body();
			figure.position.set(on.x, 0, on.z + 0.35);
			const s = new Spider(figure, model.clips, land);
			s.hit(new Vector3());
			return [...Array(240)].filter(() => s.update(1 / 30, new Vector3(on.x, 0, on.z - 0.35))).length;
		};
		expect(bites()).toBeGreaterThan(0);
		(w.block(Math.floor(on.x / SPAN), Math.floor(on.z / SPAN)).fixtures ??= []).push({ id: 'new', kind: 'gate', ...on, faces: AROUND.findIndex(([, dz]) => dz === 1) as 0, w: CELL, h: 2.5 });
		expect(bites()).toBe(0);
	});

	it('take the ramp to someone on the first shelf of a cavern', () => {
		const d = dice(1);
		const random = () => d(4096) / 4096;
		let [tried, came] = [0, 0];
		for (let seed = 1; seed <= 12; seed++) {
			const w = new Warren(seed);
			for (const level of [1, 2]) {
				const from = { x: w.start.x + level * APART * SPAN, z: w.start.z };
				while (w.scout(from));
				const land = ground(w);
				for (const { bx, bz } of w.near(from, 26)) {
					const { ledges, open } = w.block(bx, bz);
					if (!ledges) continue;
					const all = Array.from(open, (is, i) => ({ is, i })).filter(({ is, i }) => is && !ledges.lean[i]);
					const at = ({ i }: { i: number }) => {
						const p = new Vector3((bx * BLOCK + (i % BLOCK) + 0.5) * CELL, 0, (bz * BLOCK + Math.floor(i / BLOCK) + 0.5) * CELL);
						return p.setY(land.ground(p.x, p.z));
					};
					const dry = (p: Vector3) => land.dry(p.x, p.z, p.y);
					const low = all.filter(({ i }) => !ledges.lift[i]).map(at).filter(dry);
					for (const prey of all.filter(({ i }) => ledges.lift[i] > 0 && ledges.lift[i] < 1).map(at).filter(dry)) {
						const begins = low.find((p) => p.distanceTo(prey) > 3 && p.distanceTo(prey) < 6 && land.sees(p.clone().setY(p.y + 0.13), prey));
						if (!begins) continue;
						tried++;
						const figure = model.body();
						figure.position.copy(begins);
						const s = new Spider(figure, model.clips, land, null, random);
						s.hit(new Vector3());
						for (let t = 0, bitten = false; t < 15 && !bitten; t += 1 / 30) came += +(bitten = !!s.update(1 / 30, prey));
					}
				}
			}
		}
		expect(tried).toBeGreaterThan(20);
		// Of the rest it is too far round for some, and a pool is in the way of others.
		expect(came / tried).toBeGreaterThan(0.6);
	});
});
