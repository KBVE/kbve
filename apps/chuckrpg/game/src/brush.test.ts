import { PerspectiveCamera, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { PLANTS, faces, painted, spots, strip } from './brush';

describe('what grows on the ground', () => {
	it('is drawn wherever a camera sees it, and not all about', () => {
		const slices = spots(0.42, 12, 28);
		for (const aspect of [0.6, 1.8, 2.4])
			for (let yaw = 0; yaw < 6.3; yaw += 0.37)
				for (const pitch of [-1.2, -0.6, -0.2, 0, 0.5]) {
					const eye = new PerspectiveCamera(55, aspect, 0.05, 900);
					eye.rotation.set(pitch, yaw, 0, 'YXZ');
					eye.updateMatrixWorld();
					const at = new Vector3();
					const missed = slices.flatMap((part, n) =>
						faces(n, eye) ? [] : part.filter(([x, z], i) => i % 9 === 0 && [-12, -1.7, 4].some((y) => {
							if (at.set(x * 0.42, y, z * 0.42).applyMatrix4(eye.matrixWorldInverse).z >= 0) return false;
							at.applyMatrix4(eye.projectionMatrix);
							return Math.abs(at.x) < 1 && Math.abs(at.y) < 1;
						})),
					);
					expect(missed, `${aspect} ${yaw} ${pitch}`).toEqual([]);
					if (aspect === 1.8 && !pitch) expect(slices.filter((_, n) => faces(n, eye)).length).toBeLessThan(8);
				}
	});

	it('has strips of tufts that cover the ground at their foot and thin out toward the top', () => {
		const data = strip();
		const there = Array.from({ length: 48 }, (_, y) => Array.from({ length: 256 }, (_, x) => data[(y * 256 + x) * 4 + 3] > 0).filter(Boolean).length / 256);
		expect(there[0]).toBeGreaterThan(0.5);
		expect(there[0]).toBeLessThan(1);
		expect(there[24]).toBeLessThan(there[0]);
		expect(there[47]).toBe(0);
	});

	it('has tufts that each stand on their picture\'s lower edge, and touch no other', () => {
		const data = painted();
		const side = Math.sqrt(data.length / 4 / PLANTS);
		const there = (pick: number, x: number, y: number) => data[(y * side * PLANTS + pick * side + x) * 4 + 3] > 0;
		for (let pick = 0; pick < PLANTS; pick++) {
			const [row, column] = [(y: number) => Array.from({ length: side }, (_, x) => there(pick, x, y)), (x: number) => Array.from({ length: side }, (_, y) => there(pick, x, y))];
			expect(row(0).some(Boolean), `${pick}`).toBe(true);
			expect(row(Math.floor(side * 0.45)).some(Boolean), `${pick}`).toBe(true);
			expect([...column(0), ...column(side - 1), ...row(side - 1)].some(Boolean), `${pick}`).toBe(false);
		}
	});
});
