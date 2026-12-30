import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import { topInstanceFirst } from './graphGeo';

const hit = (object: THREE.Object3D, instanceId: number, distance: number) =>
	({ object, instanceId, distance }) as THREE.Intersection;

describe('topInstanceFirst', () => {
	const files = new THREE.Object3D();
	const dirs = new THREE.Object3D();

	it('ignores float noise between instances of one mesh', () => {
		const a = hit(files, 3, 99.00000001);
		const b = hit(files, 7, 99.00000002);
		const order = (hits: THREE.Intersection[]) =>
			topInstanceFirst(hits).map((h) => h.instanceId);
		expect(order([a, b])).toEqual([7, 3]);
		expect(order([b, a])).toEqual([7, 3]);
	});

	it('still lets the nearer tier win over a higher instance', () => {
		const file = hit(files, 1, 99);
		const dir = hit(dirs, 50, 100);
		expect(topInstanceFirst([dir, file])[0]).toBe(file);
	});
});
