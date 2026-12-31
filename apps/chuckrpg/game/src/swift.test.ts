import { Bone, Group, Matrix4, Mesh, Object3D, Skeleton, SkinnedMesh, BufferGeometry, BufferAttribute, MeshBasicMaterial } from 'three';
import { clone } from 'three/addons/utils/SkeletonUtils.js';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { holding, quicken } from './swift';

const { add, attach } = Object3D.prototype;
const { update } = Skeleton.prototype;
afterAll(() => {
	Object.assign(Object3D.prototype, { add, attach });
	Skeleton.prototype.update = update;
});
beforeAll(quicken);

let s = 5;
const dice = () => (s = (s * 16807) % 2147483647) / 2147483647 - 0.5;
const strew = (o: Object3D) => {
	o.position.set(dice() * 4, dice() * 4, dice() * 4);
	o.quaternion.set(dice(), dice(), dice(), dice()).normalize();
};

const skinned = () => {
	const bones = Array.from({ length: 5 }, () => new Bone());
	bones.slice(1).forEach((b, i) => bones[i].add(b));
	const g = new BufferGeometry().setAttribute('position', new BufferAttribute(new Float32Array(9), 3));
	const mesh = new SkinnedMesh(g, new MeshBasicMaterial());
	const root = new Group().add(mesh, bones[0]);
	mesh.bind(new Skeleton(bones));
	mesh.skeleton.computeBoneTexture();
	return { root, mesh, bones, skeleton: mesh.skeleton };
};

describe('a skeleton', () => {
	it('is what three makes of it, and is sent again only when it has moved', () => {
		const { root, bones, skeleton } = skinned();
		for (let n = 0; n < 5; n++) {
			bones.forEach(strew);
			root.updateMatrixWorld(true);
			const was = skeleton.boneTexture!.version;
			skeleton.update();
			expect(skeleton.boneTexture!.version).toBe(was + 1);
			bones.forEach((b, i) => expect(skeleton.boneMatrices!.slice(i * 16, i * 16 + 16)).toEqual(new Float32Array(new Matrix4().multiplyMatrices(b.matrixWorld, skeleton.boneInverses[i]).elements)));
			skeleton.update();
			root.updateMatrixWorld(true);
			skeleton.update();
			expect(skeleton.boneTexture!.version).toBe(was + 1);
		}
	});

	it('is worked out once for all the pictures of what stays where it is', () => {
		const { root, bones, skeleton } = skinned();
		const { version } = skeleton.boneTexture!;
		const told = () => skeleton.boneTexture!.version - version;
		const go = () => {
			bones.forEach(strew);
			root.updateMatrixWorld(true);
			skeleton.update();
		};
		holding(() => {
			go();
			expect(told()).toBe(1);
			go();
			expect(told()).toBe(1);
		});
		holding(go);
		expect(told()).toBe(2);
		go();
		go();
		expect(told()).toBe(4);
	});
});

describe('bones', () => {
	const seen = (root: Object3D) => {
		const all: Object3D[] = [];
		root.traverseVisible((o) => all.push(o));
		return all;
	};

	it('are gone through only as far as something hangs on them', () => {
		const { root, bones, mesh } = skinned();
		expect(seen(root)).toEqual([root, mesh]);
		const hat = new Mesh();
		const box = new Group().add(hat);
		bones[2].add(box);
		expect(seen(root)).toEqual([root, mesh, bones[0], bones[1], bones[2], box, hat]);
		const twin = clone(root);
		expect(seen(twin).length).toBe(7);
		bones[4].attach(new Mesh());
		expect(seen(root).length).toBe(10);
	});

	it('are so however they are put together', () => {
		const [hip, knee, foot, shoe] = [new Bone(), new Bone(), new Bone(), new Mesh()];
		foot.add(shoe);
		knee.add(foot);
		hip.add(knee);
		const root = new Group().add(hip);
		expect(seen(root)).toContain(shoe);
		expect(seen(clone(root)).length).toBe(5);
	});
});
