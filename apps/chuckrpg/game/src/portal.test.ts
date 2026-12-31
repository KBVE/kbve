import { PerspectiveCamera, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Portal, beside } from './portal';
import { DOOR, KEEPER, footing } from './realm';
import type { Footing } from './walker';
import { Warren } from './warren';

const bare: Footing = { collide: () => {}, ground: () => 0, struck: () => null };

describe('a portal', () => {
	it('opens near the altar, and not where there is no room or behind a wall', () => {
		const at = beside({ x: 0, z: 0 }, { x: 0, z: -1.5 }, bare)!;
		expect(Math.hypot(at.x, at.z + 1.5)).toBeLessThan(0.6);
		const walled: Footing = { ...bare, struck: (_, to) => (to.z < 0.1 ? { at: to, normal: new Vector3() } : null) as ReturnType<Footing['struck']> };
		expect(beside({ x: 0, z: 0 }, { x: 0, z: -1.5 }, walled)!.z).toBeGreaterThan(0);
		expect(beside({ x: 0, z: 0 }, { x: 0, z: -1.5 }, { ...bare, collide: (p) => void (p.x += 1) })).toBeNull();
	});
	it('finds room by the altars of a dungeon', () => {
		let [all, found] = [0, 0];
		for (let seed = 1; seed <= 6; seed++) {
			const warren = new Warren(seed);
			for (const altar of warren.props(warren.start, 60).filter((p) => p.kind === 'altar'))
				for (const [dx, dz] of [[0, 1.2], [0, -1.2], [1.2, 0], [-1.2, 0]]) {
					const feet = { x: altar.x + dx, z: altar.z + dz };
					const pushed = { ...feet };
					warren.footing.collide(pushed, 0.3, 0);
					if (Math.hypot(pushed.x - feet.x, pushed.z - feet.z) > 1e-4) continue;
					all++;
					if (beside(feet, altar, warren.footing)) found++;
				}
		}
		expect(all).toBeGreaterThan(5);
		expect(found).toBe(all);
	});
	it('shows what is beyond the other, and nothing behind it', () => {
		const [way, other] = [new Portal(), new Portal(true)];
		way.call({ x: 5, z: 5 }, { x: 5, z: 8 });
		other.call({ x: 0, z: 0 }, { x: 3, z: 0 });
		const [eye, there] = [new PerspectiveCamera(55, 1.5, 0.05, 40), new PerspectiveCamera()];
		eye.position.set(5, 1.6, 7);
		eye.updateMatrixWorld();
		way.look(eye, other, there);
		const on = (x: number) => new Vector3(x, 1.6, 0).applyMatrix4(there.matrixWorldInverse).applyMatrix4(there.projectionMatrix);
		expect(there.position.x).toBeCloseTo(-2);
		expect(on(4).x).toBeCloseTo(0);
		expect(Math.abs(on(4).z)).toBeLessThan(1);
		expect(on(-0.5).z).toBeLessThan(-1);
		// Shaders work a depth out from the third row and back by the inverse: near and far alone do not tell it.
		const { elements: e } = there.projectionMatrix;
		const at = new Vector3(0.7, -0.4, -6);
		expect(at.clone().applyMatrix4(there.projectionMatrix).z).toBeCloseTo((e[2] * at.x + e[6] * at.y + e[10] * at.z + e[14]) / -at.z, 5);
		expect(at.clone().applyMatrix4(there.projectionMatrix).applyMatrix4(there.projectionMatrixInverse).distanceTo(at)).toBeLessThan(1e-3);
	});
	it('takes only who steps into it once it is open, and lets them out before it', () => {
		const way = new Portal();
		way.call({ x: 5, z: 5 }, { x: 5, z: 8 });
		const on = { x: 0, z: -0.05 };
		expect(way.takes({ x: 5, z: 5.1 }, on)).toBe(false);
		for (let i = 0; i < 90; i++) way.update(1 / 60);
		expect([{ x: 5, z: 5.13 }, { x: 5, z: 5.3 }, { x: 6, z: 5.13 }].map((at) => way.takes(at, on))).toEqual([true, false, false]);
		const other = new Portal(true);
		other.call({ x: 0, z: 0 }, { x: 3, z: 0 });
		for (const z of [5.1, 4.9]) {
			const { at, turn } = way.exit(new Vector3(5.2, 1.6, z), other);
			expect(at.x).toBeCloseTo(0.1);
			// Whoever stops there, or goes on, is not taken back.
			for (let i = 0; i < 90; i++) other.update(1 / 60);
			for (const by of [0, 0.01, 0.03]) expect(other.takes(at, { x: by, z: 0 })).toBe(false);
			expect(other.takes(at, { x: -0.03, z: 0 })).toBe(true);
			expect(other.takes({ x: 0.05, z: 0 }, { x: 0, z: 0 })).toBe(false);
			expect(Math.abs(at.z)).toBeCloseTo(0.2);
			// Whoever walks in walks out of its front.
			const walks = new Vector3(0, 0, 5 - z).normalize().applyAxisAngle(new Vector3(0, 1, 0), turn);
			expect(walks.x).toBeCloseTo(1);
		}
		way.wanted = false;
		for (let i = 0; i < 90; i++) way.update(1 / 60);
		expect(way.mesh.visible).toBe(false);
	});
});

describe('the soul realm', () => {
	it('holds whoever walks in it, out of the keeper and the pillars', () => {
		for (let i = 0; i < 400; i++) {
			const at = { x: Math.sin(i * 7.1) * 20, z: Math.cos(i * 3.7) * 20 };
			footing.collide(at, 0.3);
			expect(Math.hypot(at.x, at.z - 4)).toBeLessThan(10.6);
			expect(Math.hypot(at.x - KEEPER.x, at.z - KEEPER.z)).toBeGreaterThan(0.3);
		}
	});
	it('has a clear way from the door to the keeper', () => {
		const at = { x: DOOR.x, z: DOOR.z - 1 };
		for (let i = 0; i < 200; i++) {
			at.z -= 0.05;
			footing.collide(at, 0.3);
		}
		expect(Math.hypot(at.x - KEEPER.x, at.z - KEEPER.z)).toBeLessThan(1);
	});
});
