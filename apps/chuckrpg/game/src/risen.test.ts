import { describe, expect, it } from 'vitest';
import { heard, holds, stands, told } from './risen';
import { CUTS } from './sever';
import { Skills, needs } from './skill';

const bit = (limb: string) => 1 << CUTS.findIndex((c) => c.limb === limb);
const at = (level: number) => ({ skills: new Skills({ necromancy: needs('necromancy', level) }) });

describe('the raised', () => {
	it('stand without an arm, but not without a head or any of a leg', () => {
		expect(stands(0)).toBe(true);
		expect(stands(CUTS.reduce((all, c, i) => (/(arm|hand)_l$/.test(c.limb) ? all | (1 << i) : all), 0))).toBe(true);
		const last = (limb: string) => CUTS.reduce((all, c, i) => (c.limb === limb ? all | (1 << i) : all), 0);
		for (const limb of ['head', 'thigh_l', 'shin_r', 'foot_l']) expect(stands(last(limb)), limb).toBe(false);
		expect(bit('head')).toBe(1);
	});

	it('are one at first, and three for who has practised', () => {
		expect([0, 4, 5, 14, 15, 99].map((l) => holds(at(l)))).toEqual([1, 1, 2, 2, 3, 3]);
	});

	it('are told of with the face they had, in what the zone lets through', () => {
		for (const [kind, face] of [['bandit', 3], ['skeleton', null]] as const) {
			expect(told(kind, face)).toMatch(/^[a-z0-9-]+$/);
			expect(heard(told(kind, face))).toEqual({ kind, face });
		}
		expect(heard('bandit')).toBeNull();
	});
});
