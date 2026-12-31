import { BufferGeometry, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Fall, boughs, bundles, chops, girth, meets, middling, pruned, spine, type Hack } from './bough';
import { DETAILS, KINDS, SHADE, shape, solid, type Shape } from './tree';

const grouped = (s: Shape): BufferGeometry => {
	const g = solid(s);
	const first = s.index.findIndex((i) => s.lie[i * 2] >= 0);
	g.addGroup(0, first < 0 ? s.index.length : first, 0);
	if (first >= 0) g.addGroup(first, s.index.length - first, 1);
	return g;
};
const KINDLY = KINDS.map((k, i) => ({ k, i })).filter(({ k }) => k.build === 'spreading' || k.build === 'upright');
const side = new Vector3(0, -1, 0);
const hack = (n: number, deep = 1): Hack => ({ n, deep, from: side });
/** Its faces, by their corners' places. */
const area = (g: BufferGeometry) => {
	const [p, index] = [g.getAttribute('position'), g.index!.array];
	const at = (i: number) => new Vector3().fromBufferAttribute(p, index[i]);
	let sum = 0;
	for (let i = 0; i < index.length; i += 3) sum += at(i + 1).sub(at(i)).cross(at(i + 2).sub(at(i))).length() / 2;
	return sum;
};

describe('the boughs of a tree', () => {
	it('are cut off clear of the trunk, on every kind that has any', () => {
		for (const { k, i } of KINDLY) {
			const all = boughs(k);
			expect(all.length, `${i}`).toBeGreaterThan(3);
			expect(new Set(all.map((b) => b.n)).size).toBe(all.length);
			for (const b of all) expect(girth(b, 1), `${i}`).toBeGreaterThan(0.05);
		}
		for (const k of KINDS.filter((k) => k.build === 'pine' || k.build === 'bush')) expect(boughs(k)).toEqual([]);
	});

	it('are what their corners say, in the tree as it is drawn and in its shadow', () => {
		for (const { k, i } of KINDLY)
			for (const d of [DETAILS[0], SHADE]) {
				const s = shape(k, d);
				expect(s.bough!.length).toBe(s.position.length / 3);
				for (const b of boughs(k)) {
					const first = s.bough!.indexOf(b.n);
					const middle = new Vector3();
					const n = d.sides[1];
					for (let c = 1; c <= n; c++) middle.add(new Vector3().fromArray(s.position, (first + c) * 3));
					expect(middle.divideScalar(n).distanceTo(b.from), `${i} ${b.n}`).toBeLessThan(0.01);
				}
				// No face goes from one to another.
				for (let f = 0; f < s.index.length; f += 3) expect(new Set([0, 1, 2].map((c) => s.bough![s.index[f + c]])).size).toBe(1);
			}
	});

	it('come away with all that grows on them, and leave the rest as it was', () => {
		const { k } = KINDLY[0];
		const s = shape(k, DETAILS[0]);
		const g = grouped(s);
		const all = boughs(k);
		const { tree, off } = pruned(g, s.bough!, all, [hack(1), hack(2)]);
		expect([...off.keys()].sort()).toEqual([1, 2]);
		// Only the ends of bare wood are new, two to each.
		const ends = all.slice(0, 2).reduce((sum, b) => sum + 2 * Math.PI * girth(b, 1) ** 2, 0);
		const now = area(tree) + [...off.values()].reduce((sum, o) => sum + area(o), 0);
		expect(Math.abs(now - area(g) - ends)).toBeLessThan(ends * 0.25);
		for (const o of [tree, ...off.values()]) {
			expect(Array.from(o.getAttribute('position').array).every(Number.isFinite)).toBe(true);
			expect(o.groups.map((p) => p.materialIndex)).toEqual([0, 1]);
			expect(Math.max(...Array.from(o.index!.array))).toBeLessThan(o.getAttribute('position').count);
		}
	});

	it('show bare wood that faces out where they are cut through', () => {
		for (const { k, i } of KINDLY) {
			const s = shape(k, DETAILS[0]);
			for (const b of boughs(k)) {
				const { tree, off } = pruned(grouped(s), s.bough!, boughs(k), [hack(b.n)]);
				const way = b.to.clone().sub(b.from).normalize();
				for (const [g, out] of [[tree, 1], [off.get(b.n)!, -1]] as const) {
					const [p, grain, index] = [g.getAttribute('position'), g.getAttribute('aGrain'), g.index!.array];
					let some = 0;
					for (let f = 0; f < g.groups[0].count; f += 3) {
						if (grain.getY(index[f]) !== 2) continue;
						some++;
						const [x, y, z] = [0, 1, 2].map((c) => new Vector3().fromBufferAttribute(p, index[f + c]));
						expect(y.sub(x).cross(z.sub(x)).dot(way) * out, `${i} ${b.n}`).toBeGreaterThan(0);
					}
					expect(some).toBe(DETAILS[0].sides[1]);
				}
			}
		}
	});

	it('are cut into deeper with each stroke, from the side that is struck', () => {
		const { k } = KINDLY[0];
		const s = shape(k, DETAILS[0]);
		const [b] = boughs(k);
		const heart = b.from.clone().lerp(b.to, b.cut);
		const lowest = (deep: number) => {
			const g = pruned(grouped(s), s.bough!, [b], [hack(b.n, deep)]).tree;
			const [p, grain] = [g.getAttribute('position'), g.getAttribute('aGrain')];
			let low = Infinity;
			for (let i = 0; i < p.count; i++) if (grain.getY(i) === 2) low = Math.min(low, new Vector3().fromBufferAttribute(p, i).distanceTo(heart));
			return low;
		};
		expect(lowest(0.5)).toBeLessThan(lowest(0.25));
	});

	it('take more strokes and give more the thicker they are, and never nothing', () => {
		expect(chops(0.34)).toBeGreaterThan(chops(0.12));
		expect(bundles(0.34, 0)).toBeGreaterThan(bundles(0.12, 0));
		expect(bundles(0.34, 1)).toBe(bundles(0.34, 0) - 1);
		expect(bundles(0.1, 9)).toBe(1);
	});
});

describe('the look on a bough', () => {
	const [from, to] = [new Vector3(0, 2, 0), new Vector3(1, 2, 0)];
	it('knows how far along it is and how wide of it', () => {
		const got = meets(new Vector3(0.25, 2.1, -1), new Vector3(0, 0, 1), from, to)!;
		expect(got.along).toBeCloseTo(0.25);
		expect(got.off).toBeCloseTo(0.1);
		expect(got.far).toBeCloseTo(1);
	});
	it('is on nothing behind it', () => {
		expect(meets(new Vector3(0.25, 2, 1), new Vector3(0, 0, 1), from, to)).toBeNull();
	});
});

describe('a bough that is cut off', () => {
	const flat = () => 0;
	const stick = (tip = 2.6) => Array.from({ length: 12 }, (_, i) => new Vector3(i * 0.3, 2.4 + ((tip - 2.4) * i) / 11, i % 3 ? 0.15 : -0.15));
	it('comes down and lies still along the ground, not in it', () => {
		for (const slope of [flat, ({ x }: Vector3) => x * 0.35]) {
			const points = stick(3.4);
			const f = new Fall(points);
			f.spin.set(0, 0, -0.6);
			let t = 0;
			for (; !f.lies && t < 10; t += 1 / 60) f.update(1 / 60, slope);
			expect(t).toBeGreaterThan(0.5);
			expect(t).toBeLessThan(6.1);
			const high = points.map((p) => p.clone().applyMatrix4(f.matrix())).map((p) => p.y - slope(p));
			expect(Math.min(...high)).toBeGreaterThan(-0.06);
			expect(Math.max(...high)).toBeLessThan(0.5);
		}
	});
	it('falls the same in slow frames', () => {
		const f = new Fall(stick());
		for (let t = 0; t < 8; t += 0.1) f.update(0.1, flat);
		expect(f.at.y).toBeGreaterThan(-0.05);
		expect(f.at.y).toBeLessThan(0.6);
	});
});

describe('a trunk that is cut up as it lies', () => {
	it('is left from where it was last cut, closed there with bare wood, whatever kind it is', () => {
		for (const { k, i } of KINDS.map((k, i) => ({ k, i })).filter(({ k }) => k.build !== 'bush')) {
			const s = shape(k, DETAILS[0]);
			const line = spine(k);
			const top = line[line.length - 1].at.y;
			for (const low of [0.9, top * 0.45]) {
				const h = low + (top - low) * 0.3;
				const { tree } = pruned(grouped(s), s.bough!, boughs(k), [], { line, low, cut: { h, deep: 0.5, from: new Vector3(1, 0, 0) } });
				const [p, n, grain, index] = [tree.getAttribute('position'), tree.getAttribute('normal'), tree.getAttribute('aGrain'), tree.index!.array];
				expect(Array.from(p.array).every(Number.isFinite), `${i}`).toBe(true);
				let ends = 0;
				for (let f = 0; f < tree.groups[0].count; f += 3) {
					if (![0, 1, 2].every((c) => grain.getY(index[f + c]) === 2 && n.getY(index[f + c]) === -1)) continue;
					ends++;
					const [x, y, z] = [0, 1, 2].map((c) => new Vector3().fromBufferAttribute(p, index[f + c]));
					expect(y.sub(x).cross(z.sub(x)).y, `${i}`).toBeLessThan(0);
					expect(Math.abs(x.y - low), `${i}`).toBeLessThan(0.25);
				}
				expect(ends, `${i}`).toBe(DETAILS[0].sides[0]);
				// No frond of a pine hangs from what is gone.
				if (k.build === 'pine') {
					const all = pruned(grouped(s), s.bough!, [], [], { line, low: 0, cut: null }).tree;
					if (low > 1) expect(tree.groups[1].count, `${i}`).toBeLessThan(all.groups[1].count);
					expect(tree.groups[1].count, `${i}`).toBeGreaterThan(0);
				}
				// The cut goes in from the side it is struck on, half through.
				const { at, r } = middling(line, h);
				let flat = 0;
				for (let c = 0; c < p.count; c++) if (grain.getY(c) === 2 && n.getY(c) !== -1 && Math.abs(p.getY(c) - at.y) < 0.15 && Math.abs(p.getX(c) - at.x) < 0.002) flat++;
				if (r > 0.08) expect(flat, `${i}`).toBeGreaterThan(8);
			}
		}
	});
});
