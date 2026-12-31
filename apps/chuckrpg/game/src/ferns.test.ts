import { Group, MeshBasicMaterial, Vector3 } from 'three';
import { afterEach, describe, expect, it } from 'vitest';
import { Ferns } from './ferns';
import { courses, type Litter } from './masonry';
import { BURNS, scene } from './psx';

const SPOTS: Parameters<Litter>[] = [0, 1, 2].map((i) => [new Vector3(i * 2, 0, 1), i, i / 3]);
const bed = (ferns: Ferns) => {
	const mesh = ferns.plant(SPOTS)!;
	new Group().add(mesh);
	return mesh;
};
const lit = (mesh: ReturnType<typeof bed>) => {
	const a = mesh.geometry.getAttribute('aRoot');
	return Array.from({ length: a.count }, (_, i) => a.getW(i));
};

describe('ferns', () => {
	afterEach(() => void (scene.uNow.value = 0));

	it('are each lit once and alone, and burn away in their time', () => {
		const ferns = new Ferns(new MeshBasicMaterial());
		const mesh = bed(ferns);
		scene.uNow.value = 5;
		const [one, ...none] = ferns.near({ x: 2.2, z: 1 }, 0.5);
		expect(none).toEqual([]);
		expect(ferns.light(one)).toBe(true);
		expect(ferns.light(one)).toBe(false);
		const all = lit(mesh);
		all.forEach((w, i) => expect(w).toBe(i >= one.first && i < one.first + one.count ? 5 : -1));
		expect(ferns.near({ x: 2, z: 1 }, 9).length).toBe(2);
		scene.uNow.value = 5 + BURNS / 2;
		expect(ferns.burnt(one)).toBeCloseTo(0.5);
		scene.uNow.value = 99;
		expect(ferns.burnt(one)).toBe(1);
	});

	it('stay burnt when their block is made again', () => {
		const ferns = new Ferns(new MeshBasicMaterial());
		const mesh = bed(ferns);
		scene.uNow.value = 3;
		ferns.light(ferns.near({ x: 0, z: 1 }, 0.5)[0]);
		ferns.drop(mesh);
		expect(ferns.near({ x: 0, z: 1 }, 9)).toEqual([]);
		const was = lit(mesh);
		expect(lit(bed(ferns))).toEqual(was);
		expect(ferns.near({ x: 0, z: 1 }, 0.5)).toEqual([]);
	});

	it('grow at the foot of walls, in the same places whoever asks', () => {
		const open = (x: number, z: number) => x >= 0 && z >= 0 && x < 8 && z < 8;
		const grown = () => {
			const out: Vector3[] = [];
			for (const _ of courses(open, () => false, () => false, 0, 0, 8, undefined, undefined, undefined, (at) => out.push(at)));
			return out;
		};
		const all = grown();
		expect(all.length).toBeGreaterThan(3);
		expect(grown()).toEqual(all);
	});
});
