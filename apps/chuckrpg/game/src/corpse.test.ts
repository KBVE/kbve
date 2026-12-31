import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { gives, limbsOf, towards } from './corpse';
import { rises } from './hound';
import { stands } from './risen';
import { spelldb } from './rows';
import { CUTS, without } from './sever';
import { THROUGH, share } from './spells/bone-spear';
import { falls } from './spells/corpse-burst';
import { each } from './spells/dark-mending';
import { returned, whom } from './spells/dismiss';
import { DRINKS } from './spells/raise-dead';
import { SEAMS } from './wolf';

const torn = (gone: number, limb: string) => without(gone, CUTS.findIndex((c) => c.limb === limb));

describe('what a body is worth', () => {
	it('gives four bones, and can still be raised after the first two', () => {
		const given: [string, boolean][] = [];
		let gone = 0;
		for (let limb = gives(gone); limb; limb = gives(gone)) given.push([limb, stands((gone = torn(gone, limb)))]);
		expect(given).toEqual([['upperarm_l', true], ['upperarm_r', true], ['thigh_l', false], ['thigh_r', false]]);
		expect(limbsOf(gone)).toEqual(['head']);
	});

	it('is less of a wolf: a leg of it is a bone, but then it does not get up', () => {
		const off = (gone: number, limb: string) => SEAMS.without(gone, SEAMS.cuts.findIndex((c) => c.limb === limb));
		expect([gives(0, true), gives(off(0, 'fore_l'), true)]).toEqual(['fore_l', 'fore_r']);
		expect([rises(0), rises(off(0, 'fore_l'))]).toEqual([true, false]);
		expect(limbsOf(limbsOf(0, true).reduce(off, 0), true)).toEqual([]);
	});

	it('has nothing left once all of it is off, though a limb cut short still counts', () => {
		expect(gives(torn(0, 'hand_l'))).toBe('upperarm_l');
		expect(limbsOf(limbsOf(0).reduce(torn, 0))).toEqual([]);
	});
});

describe('the spells it feeds', () => {
	it('take less of each a spear goes through, and of those further from a burst', () => {
		const spear = Array.from({ length: THROUGH }, (_, n) => share(n));
		expect(spear[0]).toBe(1);
		expect(spear.every((s, n) => n === 0 || s < spear[n - 1])).toBe(true);
		expect(falls(0)).toBe(1);
		expect(falls(spelldb['corpse-burst'].radius)).toBeCloseTo(0.4);
		expect(falls(99)).toBeCloseTo(0.4);
	});

	it('share what is drained among the dead, and give back less blood than one drank', () => {
		expect([each(16, 1), each(16, 2), each(16, 0)]).toEqual([16, 8, 0]);
		expect(returned(1)).toBeLessThan(DRINKS);
		expect(returned(9)).toBe(DRINKS);
	});

	it('are meant for what is most nearly looked at, and not for what is too far or behind', () => {
		const at = (x: number, z: number) => new Vector3(x, 0, z);
		const find = (...all: Vector3[]) => towards(at(0, 0), at(0, 2), 10, all, (v) => v.clone());
		const [near, far, behind] = [at(1, 4), at(0.2, 8), at(0, -3)];
		expect(find(near, far, behind)).toBe(far);
		expect(find(behind, at(0, 11))).toBeNull();
	});
});

describe('whom Dismiss lets go of', () => {
	const at = (x: number, z: number, blood = true) => ({ middle: new Vector3(x, 0, z), blood });
	const [ahead, behind, golem] = [at(0, -4), at(0, 4), at(5, 0, false)];
	const [eye, way] = [new Vector3(), new Vector3(0, 0, -1)];

	it('is the one looked at, the golem too', () => {
		expect(whom([ahead, behind, golem], eye, way)).toEqual([ahead]);
		expect(whom([ahead, behind, golem], eye, new Vector3(1, 0, 0))).toEqual([golem]);
	});

	it('is all the dead when nobody is, and the golem only where there are none', () => {
		const up = new Vector3(0, 1, 0);
		expect(whom([ahead, behind, golem], eye, up)).toEqual([ahead, behind]);
		expect(whom([golem], eye, up)).toEqual([golem]);
		expect(whom([], eye, up)).toEqual([]);
	});
});
