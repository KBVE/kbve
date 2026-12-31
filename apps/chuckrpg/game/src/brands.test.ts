import { Matrix4, Object3D, ShaderMaterial, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Brands } from './brands';
import { BITE, Burning, TICK } from './burn';
import type { Foe } from './foe';
import { Fray, type Fighter, type Lure, type Side } from './fray';
import { State } from './mind';
import * as room from './room';
import type { Target } from './target';

const DT = 1 / 60;
const looks = { stick: new ShaderMaterial(), fire: new ShaderMaterial() };
const make = () => new Brands(new Object3D(), room, looks, new Matrix4());
const settle = (b: Brands, seconds = 4) => {
	for (let i = 0; i < seconds / DT; i++) b.update(DT);
};
/** Someone with a hand and nothing in it. */
const holder = (at = new Vector3(0, 1, 0)) => {
	const hand = new Object3D();
	hand.position.copy(at);
	return {
		item: null as unknown,
		fallen: null as unknown,
		hold(item: { mesh: Object3D }) {
			this.item = item;
			hand.add(item.mesh);
			item.mesh.position.set(0, 0, 0);
		},
		release() {
			const { item } = this;
			this.item = null;
			return item;
		},
	};
};

describe('a torch that is thrown', () => {
	it('comes to lie on the floor, where it can be taken', () => {
		const brands = make();
		const brand = brands.toss(new Vector3(0, 1.5, 0), new Vector3(0, 1, 0), new Vector3(0, 1, -4));
		brands.update(DT);
		expect(brands.lying()).toEqual([]);
		settle(brands);
		expect(brands.lying()).toEqual([brand]);
		const [head, foot] = brand.body!.points;
		expect(Math.max(head.at.y, foot.at.y)).toBeLessThan(0.1);
		expect(Math.min(head.at.y, foot.at.y)).toBeGreaterThan(0);
		// It is still there for the taking while it looks for what it lies on.
		brand.body!.wake();
		brands.update(DT);
		expect(brands.lying()).toEqual([brand]);
		brands.remove(brand);
		expect(brands.all).toEqual([]);
	});

	it('is dropped by whoever falls with it, and by whoever loses the hand', () => {
		for (const lose of [(f: ReturnType<typeof holder>) => (f.fallen = {}), (f: ReturnType<typeof holder>) => f.release()]) {
			const brands = make();
			const brand = brands.toss(new Vector3(0, 0.2, 0), new Vector3(1, 0, 0), new Vector3());
			settle(brands);
			const foe = holder();
			brands.give(brand, foe as unknown as Foe);
			settle(brands, 0.1);
			expect(brands.lying()).toEqual([]);
			expect(brand.glow.at.y).toBeGreaterThan(1);
			lose(foe);
			settle(brands);
			expect(foe.item).toBeNull();
			expect(brands.lying()).toEqual([brand]);
		}
	});

	it('goes to where a foe aims it', () => {
		const brands = make();
		const brand = brands.toss(new Vector3(0, 0.2, 0), new Vector3(1, 0, 0), new Vector3());
		settle(brands);
		const foe = holder(new Vector3(0, 1.6, 0));
		brands.give(brand, foe as unknown as Foe);
		const to = new Vector3(1.2, 1.3, -1);
		brands.hurl(foe as unknown as Foe, to, 4, 9);
		let least = Infinity;
		for (let i = 0; i < 60; i++) {
			brands.update(1 / 240);
			least = Math.min(least, brand.body!.points[0].at.distanceTo(to));
		}
		expect(least).toBeLessThan(0.25);
		expect(brand.by).toBe(4);
	});
});

describe('fire', () => {
	const burn = (health: number) => {
		const limb = { name: 'chest', health, r: 0.1, a: new Vector3(), b: new Vector3(), follow: () => limb };
		const cuts: number[] = [];
		const of = { figure: new Object3D(), limbs: [limb], fallen: null, middle: new Vector3(), cut: (l: typeof limb, harm: number) => (cuts.push(l.health), (l.health = Math.max(0, l.health - harm))) };
		return { of: of as unknown as Target, limb, cuts };
	};

	it('bites by the clock, not by the frame, and goes out', () => {
		for (const dt of [1 / 30, 1 / 144]) {
			const burning = new Burning(new Object3D(), looks.fire);
			const { of, limb, cuts } = burn(5);
			burning.kindle(of, limb as never, 3.1);
			for (let t = 0; t < 4; t += dt) burning.update(dt, () => true);
			expect(cuts).toHaveLength(Math.floor(3.1 / TICK));
			expect(limb.health).toBeCloseTo(5 - BITE * 6);
			expect(burning.all.size).toBe(0);
		}
	});

	it('does nothing while time stands still, nor to a limb that is past use', () => {
		const burning = new Burning(new Object3D(), looks.fire);
		const { of, limb, cuts } = burn(0.3);
		burning.kindle(of, limb as never, 3);
		for (let i = 0; i < 500; i++) burning.update(0, () => true);
		expect(cuts).toEqual([]);
		for (let i = 0; i < 120; i++) burning.update(DT, () => true);
		expect(cuts).toEqual([0.3]);
	});
});

class Body implements Fighter {
	figure = { rotation: { y: 0 } };
	hits = 0;
	by = null;
	armed = true;
	reach = 0.8;
	blows = 1;
	stopped = 0;
	torch = false;
	at: Vector3;
	constructor(x: number, z: number) {
		this.at = new Vector3(x, 0, z);
	}
	get bare() {
		return !this.torch;
	}
	walk(way: Vector3 | null, pace: number): void {
		if (way) this.at.addScaledVector(way, pace * DT);
	}
	face(): void {}
	raise(): void {}
}

function fetch(all: Body[], { roll = 0, side = 'foe' as Side, reach = true } = {}) {
	const lures: Lure[] = [{ at: new Vector3(2, 0.05, -5) }];
	const log: string[] = [];
	const bodies = new Map(all.map((b, i) => [i, b] as const));
	const way = (_: object, __: number, a: { x: number; z: number }, b: { x: number; z: number }) => (reach ? new Vector3(b.x - a.x, 0, b.z - a.z).normalize() : null);
	const level = {
		sees: () => true,
		way,
		lures: () => lures,
		take: (e: number, l: Lure) => {
			lures.splice(lures.indexOf(l), 1);
			bodies.get(e)!.torch = true;
			log.push(`take ${e}`);
		},
		hurl: (e: number) => {
			bodies.get(e)!.torch = false;
			log.push(`hurl ${e}`);
		},
	};
	const fray = new Fray(() => side, level, () => roll);
	const player = { at: new Vector3(), yaw: 0, dead: false };
	const states = new Set<State>();
	const run = (seconds: number) => {
		for (let i = 0; i < seconds / DT; i++) {
			fray.update(DT, bodies, player);
			for (const e of bodies.keys()) states.add(fray.mind(e)!.state);
		}
	};
	// They have to notice the player first.
	for (const b of all) b.figure.rotation.y = Math.atan2(-b.at.x, -b.at.z);
	return { log, run, states, lures };
}

describe('foes and a torch on the floor', () => {
	it('has one of them fetch it, and throw it from afar', () => {
		const { log, run } = fetch([new Body(0, -6), new Body(3, -6.5)]);
		run(8);
		expect(log).toHaveLength(2);
		expect(log[0].slice(0, 4)).toBe('take');
		expect(log[1]).toBe(log[0].replace('take', 'hurl'));
	});

	it('has those who would rather swing it come on with it', () => {
		const { log, run, states } = fetch([new Body(0, -6)], { roll: 0.9 });
		run(8);
		expect(log).toEqual(['take 0']);
		expect(states.has(State.Strike)).toBe(true);
		expect(states.has(State.Hurl)).toBe(false);
	});

	it('is left by allies, and given up where there is no way to it', () => {
		const allies = fetch([new Body(0, -6)], { side: 'ally' });
		allies.run(5);
		expect(allies.log).toEqual([]);
		const shut = fetch([new Body(0, -6)], { reach: false });
		shut.run(3);
		expect(shut.log).toEqual([]);
		expect(shut.lures).toHaveLength(1);
	});
});
