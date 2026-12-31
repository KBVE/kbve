import { Bone, BoxGeometry, BufferAttribute, MeshBasicMaterial, Object3D, Scene, Skeleton, SkinnedMesh, Texture, Vector3, type Mesh } from 'three';
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js';
import { describe, expect, it } from 'vitest';
import { Bones, lie } from './bones';
import { collide, ground } from './room';
import { Anatomy, Remains, Seams } from './sever';

const NAMES = ['spine_02', 'hand_l', 'thigh_l'];

/** A spine in the middle, a small bone of the hand beside it and a thigh below, each a box on a bone of its own. */
function someone(): Remains {
	const bones = NAMES.map((name) => Object.assign(new Bone(), { name }));
	const boxes = [[0, 1.2, 0, 0.08], [0.4, 1.2, 0, 0.06], [0.2, 0.6, 0, 0.3]].map(([x, y, z, size], joint) => {
		const g = new BoxGeometry(size, size / 2, size / 3).translate(x, y, z);
		const { count } = g.getAttribute('position');
		g.setAttribute('skinIndex', new BufferAttribute(Uint16Array.from({ length: count * 4 }, (_, i) => (i % 4 ? 0 : joint)), 4));
		g.setAttribute('skinWeight', new BufferAttribute(Float32Array.from({ length: count * 4 }, (_, i) => (i % 4 ? 0 : 1)), 4));
		return g;
	});
	const mesh = new SkinnedMesh(mergeGeometries(boxes), new MeshBasicMaterial());
	const root = new Object3D().add(mesh, ...bones);
	root.updateMatrixWorld(true);
	mesh.bind(new Skeleton(bones));
	return new Remains(mesh, new Anatomy(mesh.geometry, mesh.skeleton, new Seams([], [])), new MeshBasicMaterial());
}

const level = { collide, ground };
const way = new Vector3(1, 0, 0);

describe('bones knocked out of a body', () => {
	it('lets a small bone go from where it was, and no longer draws it on the body', () => {
		const [of, world] = [someone(), new Scene()];
		const bones = new Bones(world, level);
		const drawn = of.body.geometry.index!.count;
		expect(bones.knock(of, 0, new Vector3(0.42, 1.2, 0), way, new Texture())).toBe(true);
		expect(of.body.geometry.index!.count).toBe(drawn - 36);
		const [bone] = world.children as Mesh[];
		expect(bone.position.distanceTo(new Vector3(0.4, 1.2, 0))).toBeLessThan(0.01);
		expect(bone.geometry.getAttribute('position').count).toBe(36);
		// It is gone, so it cannot go again.
		expect(bones.knock(of, 0, new Vector3(0.42, 1.2, 0), way, new Texture())).toBe(false);
	});

	it('never takes the spine or a thigh, which hold the rest up', () => {
		const bones = new Bones(new Scene(), level);
		const of = someone();
		for (const at of [new Vector3(0, 1.2, 0), new Vector3(0.2, 0.6, 0)]) expect(bones.knock(of, 0, at, way, new Texture())).toBe(false);
		expect(of.shed.size).toBe(0);
	});

	it('looks outward whichever way the body was wound, falls flat, lies there and then goes', () => {
		const [of, world] = [someone(), new Scene()];
		const bones = new Bones(world, level);
		bones.knock(of, 0, new Vector3(0.42, 1.2, 0), way, new Texture());
		bones.splinter(of, new Vector3(0, 1, 0), way, 5, 0.2, new Texture());
		for (const { geometry: g } of world.children as Mesh[]) {
			const [p, n] = [g.getAttribute('position'), g.getAttribute('normal')];
			let out = 0;
			for (let i = 0; i < p.count; i++) out += p.getX(i) * n.getX(i) + p.getY(i) * n.getY(i) + p.getZ(i) * n.getZ(i);
			expect(out).toBeGreaterThan(0);
		}
		for (let i = 0; i < 60 * 5; i++) bones.update(1 / 60);
		expect(bones.count).toBe(6);
		for (const { position: at } of world.children) expect(at.y).toBeLessThan(0.05);
		for (let i = 0; i < 60 * 40; i++) bones.update(1 / 60);
		expect(world.children).toEqual([]);
	});

	it('finds the way a thing is longest', () => {
		const { turn, middle } = lie([-1, -0.5, 0.5, 1].flatMap((x) => [-0.1, 0.1].map((y) => new Vector3(3 + x, x + y, 0))));
		expect(middle.x).toBeCloseTo(3, 5);
		expect(Math.abs(new Vector3(1, 0, 0).applyQuaternion(turn).dot(new Vector3(1, 1, 0).normalize()))).toBeGreaterThan(0.98);
	});
});
