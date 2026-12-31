import { existsSync, readFileSync } from 'node:fs';
import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Spray, grow, leaved, painted, type Climber, type Look } from './ivy';
import { HAMLET, type Stand } from './valley';

const root = { at: new Vector3(0, 0, 0), out: new Vector3(0, 0, 1) };
/** A wall at z = 0, 4 m high and 6 m wide. */
const wall: Look = (from) => (Math.abs(from.x) < 3 && from.y > -0.2 && from.y < 4 ? from.z : 0);
const joints = ({ stems }: Climber) => stems.flatMap((s) => Array.from({ length: s.length / 4 }, (_, k) => s.slice(k * 4, k * 4 + 3)));

describe('ivy', () => {
	it('grows the same from the same seed, and otherwise from another', () => {
		expect(grow(root, 3, wall, 5)).toEqual(grow(root, 3, wall, 5));
		expect(grow(root, 3, wall, 5)).not.toEqual(grow(root, 3, wall, 6));
	});

	it('climbs from its root, close to the wall and no further than it goes', () => {
		for (let seed = 0; seed < 20; seed++) {
			const plant = grow(root, 3, wall, seed);
			expect(plant.sprays.length).toBeGreaterThan(30);
			expect(Math.max(...plant.sprays.map(([, y]) => y))).toBeGreaterThan(1.5);
			for (const [x, y, z] of [...joints(plant), ...plant.sprays]) {
				expect(Math.abs(x)).toBeLessThanOrEqual(3);
				expect(y).toBeLessThanOrEqual(4);
				expect(z).toBeGreaterThan(0);
				expect(z).toBeLessThan(0.2);
			}
		}
	});

	it('goes round what is barred to it', () => {
		const barred = (p: Vector3) => Math.abs(p.x) < 0.6 && p.y > 1 && p.y < 2;
		for (let seed = 0; seed < 20; seed++) {
			const plant = grow(root, 3.5, wall, seed, barred);
			for (const [x, y, z] of [...joints(plant), ...plant.sprays]) expect(barred(new Vector3(x, y, z))).toBe(false);
		}
	});

	it('has leaves on every stem to near its end', () => {
		const plant = grow(root, 3, wall, 3);
		for (const s of plant.stems) {
			const [x, y] = s.slice(-4);
			expect(Math.min(...plant.sprays.map((p) => Math.hypot(p[0] - x, p[1] - y)))).toBeLessThan(0.35);
		}
	});

	it('is all of a piece: each stem starts at its foot or on another, and each spray is on one', () => {
		const barred = (p: Vector3) => Math.abs(p.x) < 0.6 && p.y > 1 && p.y < 2;
		for (let seed = 0; seed < 40; seed++) {
			const { stems, sprays } = grow(root, 3.5, wall, seed, seed % 2 ? barred : undefined);
			const near = (x: number, y: number, but?: number[]) => Math.min(...stems.filter((s) => s !== but).flatMap((s) => Array.from({ length: s.length / 4 }, (_, k) => Math.hypot(s[k * 4] - x, s[k * 4 + 1] - y))));
			for (const s of stems) if (s[1] > 0.01) expect(near(s[0], s[1], s)).toBeLessThan(0.002);
			for (const [x, y, , turned, half, , tile] of sprays) {
				const back = tile === Spray.tip ? half * 0.9 : 0;
				expect(near(x - Math.sin(turned) * back, y - Math.cos(turned) * back)).toBeLessThan(tile === Spray.tip ? 0.01 : half * 0.61);
			}
		}
	});

	it('is drawn with every face out from the wall', () => {
		const g = leaved([grow(root, 3, wall, 1)]);
		const [p, n, i] = [g.getAttribute('position'), g.getAttribute('normal'), g.index!];
		const [a, b, c] = [new Vector3(), new Vector3(), new Vector3()];
		for (let t = 0; t < i.count; t += 3) {
			[a, b, c].forEach((v, k) => v.fromBufferAttribute(p, i.getX(t + k)));
			expect(b.sub(a).cross(c.sub(a)).z).toBeGreaterThanOrEqual(0);
		}
		for (let k = 0; k < n.count; k++) expect(n.getZ(k)).toBeGreaterThan(0);
	});

	it('has a picture of every spray, clear at its edges', () => {
		const { data, width } = painted();
		for (const tile of Object.values(Spray)) {
			let full = 0;
			for (let y = 0; y < 128; y++)
				for (let x = 0; x < 128; x++) {
					const on = data[(((tile >> 1) * 128 + y) * width + (tile % 2) * 128 + x) * 4 + 3] > 0;
					if (on) full++;
					if (x === 0 || y === 0 || x === 127 || y === 127) expect(on).toBe(false);
				}
			expect(full).toBeGreaterThan(1200);
		}
	});

	it('is baked for every house of the village', () => {
		for (const { house } of HAMLET) {
			const file = new URL(`./climbs/${house}.json`, import.meta.url);
			expect(existsSync(file), house).toBe(true);
			const plants = JSON.parse(readFileSync(file, 'utf8')) as Climber[];
			expect(leaved(plants).index!.count / 3, house).toBeLessThan(8000);
		}
	});

	it('grows on no wall from within', () => {
		for (const house of new Set(HAMLET.map((s) => s.house))) {
			const [plants, plan] = ['climbs', 'stands'].map((of) => JSON.parse(readFileSync(new URL(`./${of}/${house}.json`, import.meta.url), 'utf8'))) as [Climber[], Stand];
			const shut = Buffer.from(plan.indoors!, 'base64');
			// The walls count as within, so it is asked half a metre before them.
			const within = ([x, , z]: number[], [u, v]: readonly number[]) => {
				const [i, j] = [Math.floor((x + u / 2 - plan.x) / plan.cell), Math.floor((z + v / 2 - plan.z) / plan.cell)];
				return i >= 0 && j >= 0 && i < plan.nx && j < plan.nz && shut[j * plan.nx + i] === 1;
			};
			expect(plants.length, house).toBeGreaterThan(0);
			plants.forEach((p, n) => expect([...joints(p), ...p.sprays].filter((at) => within(at, p.out)).length, `${house} ${n}`).toBe(0));
		}
	});
});
