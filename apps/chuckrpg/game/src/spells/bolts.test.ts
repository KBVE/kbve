import { Group, Object3D, ShaderMaterial, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Bolts, jagged } from '../bolt';
import { Burning, TICK } from '../burn';
import { needle } from '../needle';
import { turn } from '../online/caster';
import { spelldb } from '../rows';
import { BLOW } from '../sorcery';
import { THAWS, holdsAnew } from './ice-shard';
import { EVERY as BITES, LASTS, WORTH, bites } from './ignite';
import { falls, shares } from './lightning-bolt';
import { EVERY, Venom, WORKS, takes } from './venom-bolt';

/** Goes round the same numbers again and again. */
const dice = (...all: number[]) => {
	let i = 0;
	return () => all[i++ % all.length];
};

describe('a storm', () => {
	const row = spelldb['lightning-bolt'];

	it('comes down within its reach, and never on whoever called it', () => {
		for (let i = 0; i < 500; i++) {
			const { x, z } = falls({ x: 5, z: -3 }, []);
			const far = Math.hypot(x - 5, z + 3);
			expect(far).toBeLessThanOrEqual(row.radius);
			expect(far).toBeGreaterThan(2);
		}
	});

	it('goes for someone some of the time, and comes down near them', () => {
		const at = { x: 7, z: 0 };
		expect(Math.hypot(falls({ x: 0, z: 0 }, [at], dice(0.3, 0, 0.5, 1)).x - 7)).toBeLessThan(1);
		const near = Array.from({ length: 1000 }, () => falls({ x: 0, z: 0 }, [at])).filter(({ x, z }) => Math.hypot(x - 7, z) < 1).length;
		expect(near).toBeGreaterThan(300);
		expect(near).toBeLessThan(520);
	});

	it('is one bolt that all who feel it share', () => {
		const whole = row.power / BLOW;
		expect(shares([0])).toEqual([whole]);
		expect(shares([0, 0, 0]).reduce((a, b) => a + b)).toBeCloseTo(whole);
		const [near, far] = shares([0.2, 1.5]);
		expect(near).toBeGreaterThan(far);
		expect(shares([])).toEqual([]);
	});

	it('is jagged from the one end to the other, and leaves nothing to draw', () => {
		const all = Array.from({ length: 17 }, () => new Vector3());
		const [a, b] = [new Vector3(0, 3, 0), new Vector3(1, 0, 0)];
		jagged(all, a, b, 0.4);
		expect([all[0].distanceTo(a), all[16].distanceTo(b)]).toEqual([0, 0]);
		expect(all.some((p) => Math.abs(p.z) > 0.02)).toBe(true);
		const bolts = new Bolts();
		bolts.strike(a, b, 0.1);
		bolts.update(0.01, 360);
		expect(bolts.mesh.visible).toBe(true);
		for (let i = 0; i < 40; i++) bolts.update(0.02, 360);
		expect(bolts.mesh.visible).toBe(false);
		expect(Array.from(bolts.mesh.geometry.getAttribute('aMuch').array).every((n) => n === 0)).toBe(true);
	});
});

describe('venom', () => {
	const run = (v: Venom<string>, long: number, here = true) => {
		let n = 0;
		for (let t = 0; t < long - 1e-6; t += 0.1) n += v.update(0.1, () => here).length;
		return n;
	};

	it('works for its time and no longer', () => {
		const v = new Venom<string>();
		v.add(3, 'wolf');
		expect(run(v, WORKS * 2)).toBe(WORKS / EVERY);
		expect(v.all.size).toBe(0);
	});

	it('starts over when it is thrown again, and is not worth more', () => {
		const v = new Venom<string>();
		v.add(3, 'wolf');
		expect(run(v, EVERY * 3)).toBe(3);
		v.add(3, 'wolf');
		expect(v.all.size).toBe(1);
		expect(run(v, WORKS * 2)).toBe(WORKS / EVERY);
	});

	it('leaves whoever is gone, and does nothing to bone or the dead', () => {
		const v = new Venom<string>();
		v.add(3, 'wolf');
		expect(run(v, 9, false)).toBe(0);
		expect(v.all.size).toBe(0);
		expect([takes({ bleeds: true, fallen: null }), takes({ bleeds: false, fallen: null }), takes({ bleeds: true, fallen: true })]).toEqual([true, false, false]);
	});

	it('is seen thrown by others only once it was whole', () => {
		expect([turn('venom-bolt', 1, 0), turn('venom-bolt', 0.6, 0), turn('venom-bolt', 0.9, 1)]).toEqual(['throws', null, null]);
	});
});

describe('one set smouldering', () => {
	it('is bitten as often as the row says', () => {
		let [next, all] = [BITES, 0];
		for (let t = 0; t < LASTS - 1e-6; t += 0.05) {
			const b = bites(next, 0.05);
			[next, all] = [b.next, all + b.many];
		}
		expect(all).toBe(LASTS / BITES);
		expect(all * WORTH * BLOW).toBeCloseTo(4 * spelldb.ignite.power);
	});

	it('is not hurt by the flames themselves, unless another fire is on them too', () => {
		let cuts = 0;
		const limb = { name: 'chest', bone: new Object3D(), health: 9, follow: () => ({ a: new Vector3(), b: new Vector3(0, 1, 0), r: 0.1 }) };
		const of = { figure: new Group().add(new Object3D()).children[0], limbs: [limb], fallen: null, middle: new Vector3(), cut: () => void cuts++ } as never;
		const burning = new Burning(new Group(), new ShaderMaterial());
		const run = (n: number) => {
			for (let i = 0; i < n; i++) burning.update(TICK, () => true);
		};
		burning.kindle(of, limb as never, 12, undefined, true);
		run(4);
		expect([cuts, burning.all.size]).toEqual([0, 1]);
		burning.kindle(of, limb as never, 2.1);
		run(12);
		expect([cuts, burning.all.size]).toEqual([4, 1]);
	});
});

it('a shard cannot hold the same one without end', () => {
	expect(holdsAnew(undefined, 0)).toBe(true);
	expect(holdsAnew(10, 10 + spelldb['ice-shard'].cooldown_ms / 1000)).toBe(false);
	expect(holdsAnew(10, 10 + THAWS)).toBe(true);
	expect(THAWS).toBeGreaterThan((spelldb['ice-shard'].duration_ms / 1000) * 2);
});

it('a splinter has its faces outward', () => {
	const g = needle(-0.2, [[-0.1, 0.04], [0.1, 0.05]], 0.4, 5);
	const [p, n] = [g.getAttribute('position'), g.getAttribute('normal')];
	const [at, out] = [new Vector3(), new Vector3()];
	for (let k = 0; k < p.count; k++) {
		if (Math.hypot(p.getX(k), p.getY(k)) < 1e-6) continue;
		expect(out.fromBufferAttribute(n, k).dot(at.fromBufferAttribute(p, k).setZ(0))).toBeGreaterThan(0);
	}
});
