import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { spelldb } from './rows';
import { COLD, COSTS, FIRE, LEAST, Motes, Orb, RESTS, SPELLS, blast } from './sorcery';

describe('a fireball', () => {
	it('does and costs as much as was gathered', () => {
		const [half, whole] = [blast(0.5), blast(1)];
		expect(whole.cost).toBe(spelldb.fireball.mana_cost);
		for (const k of ['worth', 'splash', 'burns', 'cost'] as const) expect(half[k]).toBeCloseTo(whole[k] / 2);
		expect(whole.splash).toBeLessThan(whole.worth);
		expect(blast(LEAST).cost).toBeGreaterThan(1);
	});

	it('is seen while it burns and not once it has burst', () => {
		const orb = new Orb(FIRE);
		orb.at(new Vector3(), 0.1, new Vector3(0, 0, 9));
		expect(orb.mesh.visible).toBe(true);
		expect(orb.mesh.material.uniforms.uTail.value.length()).toBeLessThan(5);
		orb.at(new Vector3(), 1, undefined, 1);
		expect(orb.mesh.visible).toBe(false);
	});
});

describe('spells', () => {
	it('that are not of blood take mana', () => {
		expect(SPELLS.filter((s) => COSTS[s] === 0)).toEqual(['blood-spike', 'whirlwind', 'cleave', 'rally', 'enrage', 'dismiss']);
	});

	it('hold nobody for as long as they rest', () => {
		expect(RESTS['frost-nova']).toBeGreaterThan(COLD.holds);
	});

	it('leave no sparks behind', () => {
		const motes = new Motes();
		motes.burst(new Vector3(), new Vector3(0, 1, 0), 300, 2);
		motes.update(0.1, 360);
		expect(motes.mesh.visible).toBe(true);
		for (let i = 0; i < 20; i++) motes.update(0.1, 360);
		expect(motes.mesh.visible).toBe(false);
	});
});
