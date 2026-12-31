import { describe, expect, it } from 'vitest';
import { Vector3 } from 'three';
import { CELL, struck } from './dungeon';
import { out, type Fixture } from './fixture';
import { cuts, hands, released } from './marks';
import { Builder } from './room';
import type { Stair } from './stairs';

describe('the hands by a gate', () => {
	const hall = (x: number) => x === 0;
	const hits = (from: Vector3, to: Vector3) => struck(hall, from, to);

	it('are on both walls of its hall, on the side it is let go from alone', () => {
		for (const faces of [0, 2] as const) {
			const f: Fixture = { id: 'g', kind: 'gate', x: CELL / 2, z: CELL / 2, faces, bolted: true };
			const all = released(f, hits);
			expect(all).toHaveLength(2);
			for (const { at, turn, way } of all) {
				const { position } = hands(way).build().attributes;
				for (let i = 0; i < position.count; i++) {
					const p = new Vector3().fromBufferAttribute(position, i).applyAxisAngle(new Vector3(0, 1, 0), turn).add(at);
					expect(p.clone().sub(new Vector3(f.x, 0, f.z)).dot(out(f))).toBeGreaterThan(0.2);
					expect(p.x).toBeGreaterThan(0);
					expect(p.x).toBeLessThan(CELL);
				}
			}
		}
	});

	it('are by no gate that has no bolt, and not where there is no wall', () => {
		const f: Fixture = { id: 'g', kind: 'gate', x: CELL / 2, z: CELL / 2, faces: 2, bolted: true };
		expect(released({ ...f, bolted: undefined }, hits)).toEqual([]);
		expect(released(f, () => null)).toEqual([]);
	});
});

describe('the cuts over stairs', () => {
	it('are over those that go down alone, above any head', () => {
		const of = (down: boolean) => {
			const b = new Builder();
			cuts(b, { down, x: 3, z: 5 } as Stair);
			return b;
		};
		expect(of(false).corners).toBe(0);
		const { position } = of(true).build().attributes;
		for (let i = 0; i < position.count; i++) expect(position.getY(i)).toBeGreaterThan(2.4);
	});
});
