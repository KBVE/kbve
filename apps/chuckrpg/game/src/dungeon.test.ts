import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { CELL, detour, keepIn, nearest, outlook, struck } from './dungeon';
import { GRAND, HIGH } from './room';
import { Warren } from './warren';

const cell = (at: { x: number; z: number }) => [Math.floor(at.x / CELL), Math.floor(at.z / CELL)] as const;

describe('a level of cells', () => {
	it('keeps a walker out of the walls, whatever way they push', () => {
		const r = 0.3;
		for (let seed = 0; seed < 40; seed++) {
			const { open, start } = new Warren(seed);
			const at = { ...start };
			let inside = 0;
			for (let i = 0; i < 4000; i++) {
				const a = Math.sin(i * 0.013 + seed) * 7;
				at.x += Math.cos(a) * 0.16;
				at.z += Math.sin(a) * 0.16;
				keepIn(open, at, r);
				for (let k = 0; k < 8; k++) if (!open(...cell({ x: at.x + Math.cos((k * Math.PI) / 4) * (r - 1e-6), z: at.z + Math.sin((k * Math.PI) / 4) * (r - 1e-6) }))) inside++;
			}
			expect(inside).toBe(0);
		}
	});

	it('starts the player looking into open floor, not at a wall', () => {
		for (let seed = 0; seed < 500; seed++) {
			const { open, start } = new Warren(seed);
			const yaw = outlook(open, start);
			expect(open(...cell({ x: start.x - Math.sin(yaw) * CELL, z: start.z - Math.cos(yaw) * CELL }))).toBe(true);
		}
	});

	it('never jumps a lamp in brightness as the player walks, across blocks too', () => {
		const w = new Warren(3);
		const before = new Map<string, number>();
		let most = 0;
		for (let x = 0; x < 200; x += 0.1) {
			const lit = new Map(nearest(w.torches({ x, z: 31 }), { x, z: 31 }, 4).map((n) => [`${n.torch.x},${n.torch.z}`, n.bright]));
			if (x) for (const t of new Set([...lit.keys(), ...before.keys()])) most = Math.max(most, Math.abs((lit.get(t) ?? 0) - (before.get(t) ?? 0)));
			before.clear();
			for (const [t, bright] of lit) before.set(t, bright);
		}
		expect(most).toBeLessThan(0.1);
	});

	it('lights by the torch in the next room before one behind a wall', () => {
		const open = (x: number, z: number) => z === 0 && x >= 0 && x < 8 || z === 2 && x >= 0 && x < 8 || x === 7 && z === 1;
		const at = { x: CELL / 2, z: CELL / 2 };
		const ahead = { x: 3.5 * CELL, y: 1.9, z: CELL / 2 };
		const behind = { x: CELL / 2, y: 1.9, z: 2.5 * CELL };
		expect(nearest([behind, ahead], at, 1)[0].torch).toBe(behind);
		expect(nearest([behind, ahead], at, 1, detour(open, at))[0].torch).toBe(ahead);
	});

	it('stops what flies at the first wall, floor or ceiling, from the open side', () => {
		const { open, start } = new Warren(7);
		const from = new Vector3(start.x + 0.3, 1.3, start.z - 0.2);
		const clear = (p: Vector3) => p.y > 0 && p.y < HIGH && open(...cell(p));
		for (let i = 1; i < 2000; i++) {
			const way = new Vector3(Math.sin(i), Math.sin(i * 1.7), Math.sin(i * 2.3)).normalize();
			const face = struck(open, from, from.clone().addScaledVector(way, 200))!;
			expect(face.normal.dot(way)).toBeLessThan(0);
			const far = face.at.distanceTo(from);
			let blocked = 0;
			for (let t = 0; t < far - 0.01; t += 0.1) if (!clear(from.clone().addScaledVector(way, t))) blocked++;
			expect(blocked).toBe(0);
			expect(clear(face.at.clone().addScaledVector(face.normal, -1e-4))).toBe(false);
			for (const k of ['x', 'y', 'z'] as const) expect(face.at[k] >= face.lo[k] - 1e-6 && face.at[k] <= face.hi[k] + 1e-6).toBe(true);
		}
		expect(struck(open, from, from.clone().add(new Vector3(0.1, 0, 0)))).toBe(null);
		expect(struck(open, from, from.clone())).toBe(null);
	});

	it('lets what flies up in a great hall reach its ceiling, and stops it over a way out', () => {
		const high = (x: number) => (x === 0 ? GRAND : HIGH);
		const both = (x: number, z: number) => z === 0 && (x === 0 || x === 1);
		const from = new Vector3(CELL / 2, 2, CELL / 2);
		expect(struck(both, from, new Vector3(CELL / 2, 9, CELL / 2), high)!.at.y).toBeCloseTo(GRAND, 6);
		const over = struck(both, from.setY(4), new Vector3(CELL * 1.5, 4, CELL / 2), high)!;
		expect([over.at.x, over.normal.x]).toEqual([CELL, -1]);
		expect(struck(both, from.setY(2), new Vector3(CELL * 1.5, 2, CELL / 2), high)).toBeNull();
	});
});
