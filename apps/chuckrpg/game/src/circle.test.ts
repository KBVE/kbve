import { Mesh } from 'three';
import { describe, expect, it } from 'vitest';
import { Circle, DRAWN, slow } from './circle';
import type { Game } from './game';
import { SPELLS } from './sorcery';

/** Ground that goes up by a half along x. */
const game = { outside: true, ground: { ground: ({ x }: { x: number }) => x / 2 } } as unknown as Game;
const foot = { x: 4, y: 2, z: -3 };

describe('the circle of a spell', () => {
	it('is drawn for each that takes its time and mana, and for no quick one', () => {
		expect(SPELLS.filter(slow)).toEqual(['fireball', 'mending-light', 'summon-minion', 'venom-bolt', 'raise-dead', 'bone-spear', 'corpse-burst', 'dark-mending']);
		for (const s of SPELLS) expect(DRAWN[s].corners).toBeGreaterThan(2);
		const c = new Circle(game);
		c.show(0.1, 'ice-shard', 0.5, foot);
		expect(c.mesh.visible).toBe(false);
	});

	it('lies along the slope', () => {
		const c = new Circle(game);
		c.show(0.1, 'fireball', 0.5, foot);
		const p = (c.mesh as Mesh).geometry.getAttribute('position');
		for (let i = 0; i < p.count; i++) expect(p.getY(i)).toBeCloseTo(p.getX(i) / 2 + 0.03);
	});

	it('is written as it gathers, flares as it is let go and is soon gone', () => {
		const c = new Circle(game);
		const { uPower, uWide, uWritten } = c.mesh.material.uniforms;
		c.show(0.1, 'fireball', 0.3, foot);
		const [early, wide] = [uWritten.value, uWide.value];
		c.show(0.1, 'fireball', 0.9, foot);
		expect(uWritten.value).toBeGreaterThan(early);
		const before = uPower.value;
		c.looses();
		c.show(0.05, 'fireball', 0, foot);
		expect(uPower.value).toBeGreaterThan(before);
		c.show(0.2, 'fireball', 0, foot);
		expect(uWide.value).toBeGreaterThan(wide);
		c.show(0.5, 'fireball', 0, foot);
		expect(c.mesh.visible).toBe(false);
	});

	it('only fades where the spell was broken off', () => {
		const c = new Circle(game);
		const { uPower } = c.mesh.material.uniforms;
		c.show(0.1, 'mending-light', 0.5, foot);
		const before = uPower.value;
		c.show(0.05, 'mending-light', 0, foot);
		expect(uPower.value).toBeLessThan(before);
		c.show(0.3, 'mending-light', 0, foot);
		expect(c.mesh.visible).toBe(false);
	});
});
