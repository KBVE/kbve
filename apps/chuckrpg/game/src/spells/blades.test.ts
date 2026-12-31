import { ShaderMaterial, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import type { Limb } from '../limbs';
import { Golem, LANDS, TALL, heaves, type Stance } from '../golem';
import { people } from '../people.fixture';
import { spelldb } from '../rows';
import { BLOW } from '../sorcery';
import { swung } from './cleave';
import * as rage from './enrage';
import { FROM, met, passes, worthOf } from './steel';
import { comes, hurries, picks, stands } from './summon-minion';
import * as wind from './whirlwind';

const limb = (low: number, high: number, health = 1) => ({ a: new Vector3(0, low, 0), b: new Vector3(0, high, 0), r: 0.1, health }) as Limb;

describe('a blade that goes round', () => {
	it('passes everyone once in a turn, from the left behind over the front to the right', () => {
		const at = (left: number, yaw = 0) => passes(-Math.sin(yaw + left), -Math.cos(yaw + left), yaw);
		expect(at(FROM)).toBeCloseTo(0);
		for (const yaw of [0, 1, -2.5, 9]) expect(at(0, yaw)).toBeCloseTo(at(0));
		const all = Array.from({ length: 12 }, (_, i) => at(FROM + 0.01 + i * 0.5));
		expect([...all].sort((a, b) => a - b)).toEqual(all);
	});
	it('meets the limb at its height, and none that is gone', () => {
		const [leg, chest, neck] = [limb(0.1, 0.5), limb(1, 1.3), limb(1.6, 1.7)];
		expect(met([leg, chest, neck], 1.15, 0.5)).toBe(chest);
		expect(met([leg, limb(1, 1.3, 0)], 1.15, 0)).toBe(leg);
		expect(met([limb(1, 1.3, 0)], 1.15, 0)).toBeUndefined();
	});
	it('is worth its power, and more with a sharper sword', () => {
		expect(worthOf(spelldb.cleave.power, 1)).toBe(spelldb.cleave.power / BLOW);
		expect(worthOf(4, 1.5)).toBeCloseTo(1.5 * worthOf(4, 1));
	});
	it('goes all the way at a cleave and does not turn back', () => {
		const all = Array.from({ length: 30 }, (_, i) => swung(i * 0.02));
		expect([all[0], all[29]]).toEqual([0, 1]);
		expect([...all].sort((a, b) => a - b)).toEqual(all);
	});
});

describe('a whirlwind', () => {
	it('strikes once for every second it lasts', () => {
		expect(wind.strikes(0)).toBe(0);
		expect(wind.strikes(0.2)).toBe(1);
		expect(wind.strikes(1.2)).toBe(2);
		expect(wind.strikes(wind.LASTS)).toBe(spelldb.whirlwind.cast_time_ms / 1000);
		expect(wind.strikes(99)).toBe(wind.strikes(wind.LASTS));
	});
	it('rises, and dies down after it', () => {
		expect([wind.blows(0), wind.blows(wind.LASTS / 2), wind.blows(wind.LASTS + 5)]).toEqual([0, 1, 0]);
	});
});

describe('a bloodrage', () => {
	it('lasts as long as its row says', () => {
		expect([rage.fury(0), rage.fury(4), rage.fury(spelldb.enrage.duration_ms / 1000)]).toEqual([0, 1, 0]);
	});
	it('beats twice, the second weaker', () => {
		expect(rage.beat(0.04)).toBeGreaterThan(rage.beat(0.31));
		expect(rage.beat(0.31)).toBeGreaterThan(rage.beat(0.22));
	});
	const bleeds = (all: rage.Bleeding<object>, long: number) => {
		const lost: number[] = [];
		for (let t = 0; t < long; t += 1 / 60) all.update(1 / 60, (_on, _limb, worth) => lost.push(worth) > 0);
		return lost;
	};
	it('has a wound bleed all it is worth, never a whole blow at once, and then close', () => {
		const all = new rage.Bleeding<object>();
		all.opens({}, limb(0, 1), 0.5);
		const lost = bleeds(all, rage.BLEEDS + 1);
		expect(lost.reduce((a, b) => a + b, 0)).toBeCloseTo(0.5);
		expect(Math.max(...lost)).toBeLessThan(1);
		expect(all.all.size).toBe(0);
	});
	it('has more blows on one add up', () => {
		const [all, one] = [new rage.Bleeding<object>(), {}];
		for (let i = 0; i < 3; i++) all.opens(one, limb(0, 1), 0.5);
		expect(all.all.size).toBe(1);
		expect(bleeds(all, rage.BLEEDS + 1).reduce((a, b) => a + b, 0)).toBeCloseTo(1.5);
	});
	it('forgets one that is no more', () => {
		const all = new rage.Bleeding<object>();
		all.opens({}, limb(0, 1), 3);
		all.update(rage.EVERY + 0.1, () => false);
		expect(all.all.size).toBe(0);
	});
});

describe('a golem', () => {
	const stands: Stance = { out: 1, gone: 0, walks: 0, fast: 0, blow: null, left: false, now: 0 };
	it('keeps by whoever called it, and hurries when it is left behind', () => {
		expect([comes(false, 3), comes(true, 3), comes(false, 4)]).toEqual([false, true, true]);
		expect(hurries(5)).toBeGreaterThan(hurries(2));
		expect(hurries(100)).toBe(hurries(50));
	});
	it('goes for the nearest, stays at the one it is at, and leaves those too far off', () => {
		const all = [{ of: 'a', far: 3, from: 2 }, { of: 'b', far: 2.5, from: 2 }, { of: 'c', far: 20, from: 2 }, { of: 'd', far: 1, from: 12 }];
		expect(picks(all, null)).toEqual(['b', 'a']);
		expect(picks(all, 'a')).toEqual(['a', 'b']);
	});
	it('is under the floor at first, and comes up all the way', () => {
		const ys = [0, 0.2, 0.5, 0.8, 1].map((out) => heaves(out, 0).y);
		expect(ys[0]).toBeLessThan(-TALL);
		expect(ys[4]).toBe(0);
		expect([...ys].sort((a, b) => a - b)).toEqual(ys);
	});
	const golem = () => new Golem(new ShaderMaterial(), people());
	/** Where each of its stones is, as it stands. */
	const lie = (one: Golem, stance: Partial<Stance>) => {
		one.stand(new Vector3(), 0, { ...stands, ...stance });
		one.group.updateMatrixWorld(true);
		return one.mesh.skeleton.bones.map((b) => b.getWorldPosition(new Vector3()));
	};
	const apart = (a: Vector3[], b: Vector3[]) => Math.max(...a.map((p, i) => p.distanceTo(b[i])));
	it('does not jump as it gets to its feet, nor between a blow and none', () => {
		const one = golem();
		const at = lie(one, {});
		expect(apart(lie(one, { out: 0.9999 }), at)).toBeLessThan(0.02);
		for (const blow of [0, 1]) expect(apart(lie(one, { blow }), at)).toBeLessThan(0.02);
	});
	it('stays as it is while the clock does', () => {
		const one = golem();
		const at = lie(one, { out: 0.5 });
		for (let i = 0; i < 30; i++) lie(one, { out: 0.5 });
		expect(apart(lie(one, { out: 0.5 }), at)).toBeLessThan(1e-6);
	});
	it('is one shape on the bones everyone has, and as tall as it is taken to be', () => {
		const one = golem();
		const high = Math.max(...lie(one, {}).map((p) => p.y));
		expect(high).toBeGreaterThan(TALL * 0.8);
		expect(high).toBeLessThan(TALL * 1.15);
		const { skinIndex } = one.mesh.geometry.attributes;
		expect(Math.max(...skinIndex.array)).toBe(one.mesh.skeleton.bones.length - 1);
		for (const { name } of people().body.skeleton.bones) expect(one.group.getObjectByName(name)?.name).toBe(name);
	});
	it('shuts its hand to strike', () => {
		const one = golem();
		/** How far the tip of a finger is from its wrist. */
		const reach = (stance: Partial<Stance>) => {
			lie(one, stance);
			const [tip, wrist] = ['middle_03_r', 'hand_r'].map((n) => one.group.getObjectByName(n)!.getWorldPosition(new Vector3()));
			return tip.distanceTo(wrist);
		};
		expect(reach({ blow: LANDS })).toBeLessThan(reach({}) * 0.9);
	});
	it('brings its fist down before it, and falls to pieces that lie on the floor', () => {
		const one = golem();
		const at = new Vector3(3, 2, -1);
		one.stand(at, 0, { ...stands, blow: LANDS });
		one.group.updateWorldMatrix(true, true);
		expect(one.fist(false).z).toBeGreaterThan(at.z + 0.3);
		one.crumble(new Vector3(1, 0, 0), () => 2);
		for (let i = 0; i < 180; i++) one.update(1 / 60);
		expect(one.lies).toBe(true);
		for (const b of one.mesh.skeleton.bones) expect(Math.abs(b.getWorldPosition(new Vector3()).y - 2.08)).toBeLessThan(0.06);
		for (let i = 0; i < 300; i++) one.update(1 / 60);
		expect(one.group.visible).toBe(false);
		one.stand(at, 0, stands);
		expect([one.lies, one.group.children.length]).toEqual([false, 2]);
	});
});

describe("another player's golem", () => {
	/** What is made of each word of it, with its own coming up before the first where `cast`. */
	const over = (said: boolean[], cast = false) => {
		let [heard, there] = [false, cast];
		return said.map((up) => {
			const now = stands(up, heard, there);
			if (now) there = now === 'comes';
			heard = up;
			return now;
		});
	};

	it('is there for one who came after it was raised, and falls when it does on the page of its caster', () => {
		expect(over([true, true, false, false])).toEqual(['comes', null, 'falls', null]);
	});

	it('is not raised twice, nor falls because word of it is late', () => {
		expect(over([false, false, true, true, false], true)).toEqual([null, null, null, null, 'falls']);
	});
});
