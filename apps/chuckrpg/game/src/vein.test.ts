import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { cracks } from './cracks';
import { litter } from './litter';
import { Rock, axes, face, top } from './outcrop';
import { itemdb } from './rows';
import { action } from './skill';
import { stain } from './stain';
import { boulders, footing, height, planted, road } from './valley';
import { HOLD, NEAR, PICKS, VEINS, Working, aimed, best, blows, decoys, deep, dents, frees, glints, heart, respent, ringing, rings, seam, spent } from './vein';

describe('a vein of ore', () => {
	it('lies by the first barrow for whoever is new to it, and in rock walls and boulders, tin further off and iron up by the pass', () => {
		expect(VEINS.filter((v) => !v.walled && !v.fallen).map((v) => v.ore)).toEqual(['gather-coal', 'gather-copper-ore']);
		const far = (ore: string) => Math.min(...VEINS.filter((v) => v.ore === ore).map((v) => Math.hypot(v.x, v.z - 90)));
		expect(far('gather-tin-ore')).toBeGreaterThan(far('gather-coal'));
		for (const v of VEINS) if (v.ore === 'gather-iron-ore') expect(v.foot).toBeGreaterThan(40);
	});

	it('has the slope rise behind it and room to stand before it, clear of trees and boulders', () => {
		const [trees, stones] = [planted({ x: 0, z: 0 }), boulders({ x: 0, z: 0 })];
		for (const v of VEINS) {
			if (!v.walled) continue;
			const { right, out } = axes(v);
			const at = (z: number, x = 0) => ({ x: v.x + out.x * z + right.x * x, z: v.z + out.z * z + right.z * x });
			const behind = at(-v.d / 2 - 0.4);
			expect(height(behind.x, behind.z)).toBeGreaterThan(v.foot + v.high);
			for (const side of [-1, 0, 1]) {
				const stand = at(v.d / 2 + 1, side);
				expect(Math.abs(height(stand.x, stand.z) - v.foot)).toBeLessThan(1);
				const [x, z] = [stand.x, stand.z];
				footing.collide(stand, 0.3, v.foot);
				expect(Math.hypot(stand.x - x, stand.z - z)).toBeLessThan(0.01);
			}
			for (const t of trees) expect(Math.hypot(t.x - v.x, t.z - v.z)).toBeGreaterThan(v.w / 2);
			for (const b of stones) expect(Math.hypot(b.x - v.x, b.z - v.z)).toBeGreaterThan(b.r + v.w / 2);
		}
	});

	it('in a boulder lies at the foot of a slope, in sight of the road, with room to stand before it', () => {
		const [trees, stones] = [planted({ x: 0, z: 0 }), boulders({ x: 0, z: 0 })];
		const fallen = VEINS.filter((v) => v.fallen);
		expect(new Set(fallen.map((v) => v.ore)).size).toBe(4);
		for (const v of fallen) {
			const { right, out } = axes(v);
			const at = (z: number, x = 0) => ({ x: v.x + out.x * z + right.x * x, z: v.z + out.z * z + right.z * x });
			const up = at(-9);
			expect(height(up.x, up.z)).toBeGreaterThan(v.foot + 2);
			expect(Math.abs(v.x - road(v.z))).toBeLessThan(45);
			expect(Math.abs(v.x - road(v.z))).toBeGreaterThan(8);
			for (const side of [-0.8, 0, 0.8]) {
				const stand = at(v.d / 2 + 1, side);
				expect(Math.abs(height(stand.x, stand.z) - v.foot)).toBeLessThan(1);
				const [x, z] = [stand.x, stand.z];
				footing.collide(stand, 0.3, v.foot);
				expect(Math.hypot(stand.x - x, stand.z - z)).toBeLessThan(0.01);
			}
			for (const t of trees) expect(Math.hypot(t.x - v.x, t.z - v.z)).toBeGreaterThan(v.w / 2);
			for (const b of stones) expect(Math.hypot(b.x - v.x, b.z - v.z)).toBeGreaterThan(b.r + v.w / 2);
		}
	});

	it('stains the rock most beside its seam, and less the further it has washed', () => {
		for (const v of VEINS) {
			const { right, out } = axes(v);
			const much = (u: number) => stain(v, new Vector3(v.x, v.foot + v.high * 0.7, v.z).addScaledVector(right, u).addScaledVector(out, v.d / 2))[3];
			expect(much(v.w / 2)).toBeGreaterThan(much(0));
			expect(much(v.w / 2 + 2)).toBeLessThan(much(v.w / 2) / 2);
		}
	});

	it('is still worked out in a game gone on with, and whole in one that never told of it', () => {
		const rubble = VEINS.map((_, i) => (i === 3 ? 120.4 : i === 17 ? 9 : 0));
		const kept = JSON.parse(JSON.stringify(spent(rubble))) as Record<string, number>;
		expect(Object.keys(kept).length).toBe(2);
		expect(respent(kept, 600)).toEqual(VEINS.map((_, i) => (i === 3 ? 121 : i === 17 ? 9 : 0)));
		expect(respent({ ...kept, '9999,9999': 5 }, 100)[3]).toBe(100);
		expect(respent(undefined, 600)).toEqual(VEINS.map(() => 0));
	});

	it('is of what the rows can give', () => {
		for (const v of VEINS) for (const out of action('mining', v.ore).outputs ?? []) expect(itemdb).toHaveProperty(out.item_ref);
		expect(VEINS.some((v) => action('mining', v.ore).required_level === 0)).toBe(true);
	});

	it('is struck along its seam in order, and falls to rubble after so many wrong blows', () => {
		const v = VEINS[1];
		const s = seam(v, 4, 2, 0);
		expect(s.path.length).toBe(4);
		const work = new Working(s);
		expect(work.strike(s.path[1][0], s.path[1][1])).toBe('glances');
		expect(work.strike(s.path[0][0] + NEAR * 0.5, s.path[0][1])).toBe('frees');
		for (const [u, h] of s.path.slice(1)) expect(work.strike(u, h)).toBe('frees');
		expect(work.finished).toBe(true);
		const rough = new Working(s);
		for (let i = 0; i < HOLD; i++) rough.strike(-5, -5);
		expect(rough.crumbled).toBe(true);
		expect(rough.scars.length).toBe(HOLD);
		expect(rough.strike(s.path[0][0], s.path[0][1])).toBe('glances');
	});

	it('takes blows into each place before its ore comes free, which close again if left or struck wide', () => {
		expect(deep(action('mining', 'gather-coal'))).toBe(3);
		expect(deep(action('mining', 'gather-iron-ore'))).toBe(4);
		const s = seam(VEINS[1], 4, 0, 0);
		const work = new Working(s, 3);
		const at = () => work.strike(...work.next!);
		expect([at(), at(), at()]).toEqual(['bites', 'bites', 'frees']);
		expect(work.done).toBe(1);
		at();
		work.closes();
		expect([at(), at()]).toEqual(['bites', 'bites']);
		work.strike(-5, -5);
		expect(work.bit).toBe(0);
		expect(work.done).toBe(1);
	});

	it('has false cracks that are never where the seam goes, and fewer of them with practice', () => {
		const copper = action('mining', 'gather-copper-ore');
		expect(decoys(copper, copper.required_level)).toBe(3);
		expect(decoys(copper, copper.outgrown_level!)).toBe(0);
		expect(glints(copper, copper.required_level)).toBe(0);
		expect(glints(copper, copper.outgrown_level!)).toBe(1);
		for (const v of VEINS)
			for (let salt = 0; salt < 20; salt++) {
				const s = seam(v, blows(copper), 3, salt);
				for (const { to } of s.forks) for (const [u, h] of s.path) expect(Math.hypot(u - to[0], h - to[1])).toBeGreaterThan(NEAR * 1.5);
				for (const [u, h] of [...s.path, ...s.forks.map((f) => f.to)]) {
					expect(Math.abs(u)).toBeLessThan(v.w / 2);
					expect(h).toBeGreaterThan(0);
					expect(h).toBeLessThan(v.high);
				}
			}
	});

	it('is found by a look at its face, where on it the look lands', () => {
		const v = VEINS[0];
		const { out } = axes(v);
		const at = face(v, 0.2, 0.5);
		const eye = at.clone().addScaledVector(out, 1.4).setY(at.y + 0.6);
		const hit = aimed(eye, at.clone().sub(eye).normalize(), VEINS, 2.3, () => true);
		expect(hit?.i).toBe(0);
		expect(hit!.u).toBeCloseTo(0.2, 1);
		expect(hit!.h).toBeCloseTo(0.5, 1);
		expect(aimed(eye, new Vector3(0, 1, 0), VEINS, 2.3, () => true)).toBeNull();
		expect(aimed(eye, at.clone().sub(eye).normalize(), VEINS, 2.3, () => false)).toBeNull();
	});

	it('frees its ore and wears the pick less with practice', () => {
		const iron = action('mining', 'gather-iron-ore');
		expect(frees(iron, 15, () => 0.99)).toEqual([{ ref: 'iron-ore', count: 1 }]);
		expect(frees(iron, 40, () => 0)).toEqual([{ ref: 'iron-ore', count: 2 }, { ref: 'emerald', count: 1 }, { ref: 'sapphire', count: 1 }]);
		expect(dents(iron, 15, false)).toBe(3);
		expect(dents(iron, 40, true)).toBeLessThan(1);
	});

	it('gives twice as far where it rings, and nothing is lost by a blow where the ore is out', () => {
		expect([0, 0.3, 1].map(rings)).toEqual([false, true, false]);
		for (const t of [0, 0.1, 0.8, 1.6]) expect(ringing(t)).toBeLessThan(ringing(0.3));
		const s = seam(VEINS[1], 4, 0, 0);
		const work = new Working(s, 3);
		// The first blow has nothing to ring.
		expect(work.strike(...work.next!, true)).toBe('bites');
		expect(work.bit).toBe(1);
		expect(work.strike(...work.next!, true)).toBe('frees');
		expect(work.strike(...s.path[0])).toBe('spent');
		expect([work.hold, work.scars.length]).toEqual([HOLD, 0]);
	});

	it('gives better picks a deeper bite where it rings, and wrong blows that do no harm', () => {
		const s = seam(VEINS[0], 4, 0, 0);
		const [u, h] = s.path[0];
		const takes = (pick: keyof typeof PICKS, deep: number) => {
			const work = new Working(s, deep);
			let n = 0;
			while (!work.done) work.strike(u, h, n++ > 0, pick);
			return n;
		};
		const bears = (pick: keyof typeof PICKS) => {
			const work = new Working(s, 3);
			let n = 0;
			for (; !work.crumbled; n++) work.strike(-5, -5, false, pick);
			return n;
		};
		expect((['pickaxe', 'bronze-pickaxe', 'iron-pickaxe', 'crystal-pickaxe', 'diamond-pickaxe'] as const).map((p) => [takes(p, 3), takes(p, 4), bears(p)])).toEqual([[2, 3, HOLD], [2, 3, HOLD + 1], [2, 2, HOLD + 2], [2, 2, HOLD + 3], [2, 2, HOLD + 4]]);
		expect((['iron-pickaxe', 'crystal-pickaxe', 'diamond-pickaxe'] as const).map((p) => [takes(p, 5), takes(p, 6)])).toEqual([[3, 3], [2, 3], [2, 2]]);
		// Without the ring a place takes as many blows as ever.
		const slow = new Working(s, 3);
		expect([1, 2, 3].map(() => slow.strike(u, h, false, 'iron-pickaxe'))).toEqual(['bites', 'bites', 'frees']);
		expect([best((r) => !/iron|crystal|diamond/.test(r)), best(() => true), best(() => false)]).toEqual(['bronze-pickaxe', 'diamond-pickaxe', null]);
	});

	it('splits to its heart only if no blow went wide', () => {
		const iron = action('mining', 'gather-iron-ore');
		const s = seam(VEINS[1], 4, 2, 0);
		const [clean, rough] = [new Working(s), new Working(s)];
		expect(rough.fooled(...s.forks[0].to)).toBe(true);
		expect(rough.strike(...s.forks[0].to)).toBe('glances');
		for (const p of s.path) for (const work of [clean, rough]) work.strike(...p);
		expect([clean.finished, clean.spotless, rough.finished, rough.spotless]).toEqual([true, true, true, false]);
		expect(heart(iron, () => 0.1)).toEqual([{ ref: 'iron-ore', count: 2 }, { ref: 'emerald', count: 1 }]);
		expect(heart(iron, () => 0.99)).toEqual([{ ref: 'iron-ore', count: 2 }]);
	});

	it('cracks further with every blow, over its face', () => {
		const v = VEINS[1];
		const rock = new Rock(v);
		const work = new Working(seam(v, 4, 2, 0), 3);
		const drawn = (grown?: number) => cracks(rock, work, grown).getAttribute('position').count;
		let had = drawn();
		for (let k = 0; k < 2; k++) {
			work.strike(...work.next!);
			expect(drawn(0.3)).toBeLessThan(drawn());
			expect(drawn()).toBeGreaterThan(had);
			had = drawn();
		}
		work.strike(...work.next!);
		work.strike(-0.2, 0.9);
		const g = cracks(rock, work);
		expect([...g.getAttribute('uv').array].every((x) => x >= 0 && x <= 1)).toBe(true);
		expect([...g.getAttribute('position').array].every(Number.isFinite)).toBe(true);
	});
});

describe('the rock of an outcrop', () => {
	it('has a shape of its own, no wider than what stops whoever walks into it', () => {
		const lines = VEINS.map((v) => [-0.5, 0, 0.5].map((u) => top(v, u).toFixed(2)).join());
		expect(new Set(lines).size).toBe(VEINS.length);
		for (const v of VEINS) {
			const { right } = axes(v);
			const at = new Rock(v).geometry.getAttribute('position');
			const p = new Vector3();
			let [low, high] = [Infinity, -Infinity];
			for (let i = 0; i < at.count; i++) {
				const x = p.fromBufferAttribute(at, i).sub(new Vector3(v.x, 0, v.z)).dot(right);
				[low, high] = [Math.min(low, x), Math.max(high, x)];
			}
			expect(Math.max(-low, high)).toBeLessThan(v.w / 2 + 0.12);
		}
	});

	it('comes apart along its seam once that is worked out: the part over it slides, the part under it stays', () => {
		const v = VEINS[1];
		const rock = new Rock(v);
		const work = new Working(seam(v, 4, 0, 1));
		expect(work.split).toBeNull();
		while (work.next) work.strike(...work.next);
		const [over, under] = [rock.on(0, 0.98), rock.on(0, 0.06)];
		rock.carve([], false, work.split);
		expect(rock.on(0, 0.98).distanceTo(over)).toBeGreaterThan(0.08);
		expect(rock.on(0, 0.06).distanceTo(under)).toBeLessThan(1e-6);
	});

	it('has loose stones about it, and one in a wall a ledge to either side that ends within the slope', () => {
		const g = litter(VEINS);
		for (const name of ['position', 'normal', 'aOwn']) expect([...g.getAttribute(name).array].every(Number.isFinite)).toBe(true);
		const p = g.getAttribute('position');
		for (const v of VEINS) {
			if (!v.walled) continue;
			const { right, out } = axes(v);
			for (const side of [-1, 1]) {
				let far = 0;
				for (let i = 0; i < p.count; i++) {
					const [x, z] = [p.getX(i) - v.x, p.getZ(i) - v.z];
					const [u, w] = [(x * right.x + z * right.z) * side, x * out.x + z * out.z];
					if (Math.hypot(x, z) > 5 || u < v.w / 2 + 2.2 || p.getY(i) < height(p.getX(i), p.getZ(i))) continue;
					far = Math.max(far, p.getY(i) - height(p.getX(i), p.getZ(i)));
					expect(w).toBeLessThan(v.d / 2 + 0.5);
				}
				expect(far).toBeLessThan(0.75);
			}
		}
	});


	it('is hollowed where it is struck and whole again after', () => {
		const v = VEINS[2];
		const rock = new Rock(v);
		const [u, h] = [0.2, 0.5];
		const { out } = axes(v);
		const depth = () => rock.on(u, h).dot(out);
		const whole = depth();
		expect(rock.on(u, h).distanceTo(face(v, u, h))).toBeLessThan(0.02);
		rock.carve([{ u, h, wide: 0.1, deep: 0.08 }]);
		expect(whole - depth()).toBeGreaterThan(0.04);
		rock.carve([], true);
		expect(rock.on(u, h).y).toBeLessThan(face(v, u, h).y - 0.1);
		rock.carve([]);
		expect(depth()).toBeCloseTo(whole, 6);
		expect([...rock.geometry.getAttribute('normal').array].every(Number.isFinite)).toBe(true);
	});

	it('is struck where the eye looks, from near and to the side', () => {
		let wide = 0;
		let all = 0;
		for (const v of VEINS) {
			const { out, right } = axes(v);
			for (const [u, h] of seam(v, 4, 0, 1).path)
				for (const side of [-0.4, 0, 0.4]) {
					const eye = new Vector3(v.x, v.foot + 1.4, v.z).addScaledVector(out, v.d / 2 + 0.95).addScaledVector(right, side);
					const hit = aimed(eye, face(v, u, h).sub(eye).normalize(), [v], 2.6, () => true, 1);
					all++;
					if (!hit || Math.hypot(hit.u - u, hit.h - h) > NEAR / 2) wide++;
				}
		}
		expect(wide / all).toBeLessThan(0.05);
	});
});
