import { describe, expect, it } from 'vitest';
import { Bone, CylinderGeometry, Float32BufferAttribute, Group, MeshBasicMaterial, Skeleton, SkinnedMesh, Uint16BufferAttribute, Vector3 } from 'three';
import { fit, flesh } from './flesh';

/** A tube 0.3 m about, 2 m long up +y, skinned to two bones: the lower half to `low`, the upper to `high`. */
function tube(): Group {
	const geometry = new CylinderGeometry(0.3, 0.3, 2, 16, 16).translate(0, 1, 0);
	const n = geometry.attributes.position.count;
	const [index, weight] = [new Uint16Array(n * 4), new Float32Array(n * 4)];
	for (let i = 0; i < n; i++) [index[i * 4], weight[i * 4]] = [geometry.attributes.position.getY(i) < 1 ? 0 : 1, 1];
	geometry.setAttribute('skinIndex', new Uint16BufferAttribute(index, 4));
	geometry.setAttribute('skinWeight', new Float32BufferAttribute(weight, 4));
	const [low, high, tip] = [new Bone(), new Bone(), new Bone()];
	[low.name, high.name, tip.name] = ['low', 'high', 'tip'];
	low.add(high);
	high.add(tip);
	[high.position.y, tip.position.y] = [1, 1];
	const mesh = new SkinnedMesh(geometry, new MeshBasicMaterial());
	mesh.name = 'body';
	const root = new Group();
	root.add(low, mesh);
	root.updateMatrixWorld(true);
	mesh.bind(new Skeleton([low, high, tip]));
	return root;
}

describe('flesh', () => {
	it('fits each bone a capsule as thick as what it moves', () => {
		const shape = fit(tube())!;
		expect(shape.body).toBe('body');
		expect(shape.limbs.map((l) => l.bone)).toEqual(['low', 'high']);
		for (const l of shape.limbs) expect(l.r).toBeCloseTo(0.3, 1);
	});

	it('is struck inside the body and not beside it, where a fatter round would be, and moves with it', () => {
		const root = tube();
		const within = flesh(root, fit(root)!);
		expect(within(new Vector3(0.2, 0.5, 0))?.name).toBe('low');
		expect(within(new Vector3(0, 1.6, 0.2))?.name).toBe('high');
		expect(within(new Vector3(0.45, 0.5, 0))).toBeNull();
		root.position.x = 5;
		root.updateMatrixWorld(true);
		expect(within(new Vector3(0.2, 0.5, 0))).toBeNull();
		expect(within(new Vector3(5.2, 0.5, 0))?.name).toBe('low');
	});
});
