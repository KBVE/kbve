import { Group, Object3D } from 'three';
import { expect, it } from 'vitest';
import { Land, stays } from './resting';

it('what stays is where it was put and not worked out again, and what is put in it later is wherever it goes', () => {
	const [land, wood, tree, bird] = [new Land(), new Group(), new Object3D(), new Object3D()];
	wood.position.x = 3;
	tree.position.y = 2;
	land.add(stays(wood.add(tree)));
	land.updateMatrixWorld();
	expect(tree.matrixWorld.elements.slice(12, 15)).toEqual([3, 2, 0]);
	const { matrixWorld } = tree;
	let times = 0;
	matrixWorld.multiplyMatrices = () => (times++, matrixWorld);
	wood.add(bird);
	for (const z of [1, 2]) {
		bird.position.z = z;
		land.settle();
		land.updateMatrixWorld();
		expect(bird.matrixWorld.elements.slice(12, 15)).toEqual([3, 0, z]);
	}
	expect(times).toBe(0);
});
